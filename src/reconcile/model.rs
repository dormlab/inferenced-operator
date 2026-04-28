//! Reconciler for `InferenceModel`.
//!
//! For each model we:
//!
//! 1. List all `InferenceHost`s.
//! 2. Filter by `spec.hostSelector` (label match) and `spec.resourceHints`
//!    (free-RAM threshold from each host's status).
//! 3. Pick up to `spec.replicas` candidates (lexicographically by host
//!    name; deterministic so reconciles are stable).
//! 4. Call each chosen bridge's `POST /admin/models` to load the model
//!    if it isn't already loaded.
//! 5. Build a Kubernetes `Service` (and `EndpointSlice`) keyed by the
//!    model name so cluster pods can call
//!    `<model>.<namespace>.svc.cluster.local:11434`.
//! 6. Update `InferenceModel.status.endpoints`.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use k8s_openapi::api::core::v1::{Service, ServicePort, ServiceSpec};
use k8s_openapi::api::discovery::v1::{Endpoint, EndpointConditions, EndpointPort, EndpointSlice};
use k8s_openapi::apimachinery::pkg::apis::meta::v1::OwnerReference;
use k8s_openapi::apimachinery::pkg::util::intstr::IntOrString;
use kube::{
    Api,
    api::{ListParams, ObjectMeta, Patch, PatchParams},
    runtime::{
        Controller,
        controller::Action,
        watcher::Config,
    },
};
use serde_json::json;
use tracing::{debug, error, info, warn};

use crate::crds::{InferenceHost, InferenceModel, InferenceModelStatus, ModelEndpoint};
use crate::error::{Error, Result};
use crate::reconcile::Context;

pub async fn run(client: kube::Client) {
    let api: Api<InferenceModel> = Api::all(client.clone());
    let ctx = Context::new(client);

    Controller::new(api, Config::default().any_semantic())
        .run(reconcile, on_error, ctx)
        .for_each(|res| async move {
            match res {
                Ok((obj, _)) => info!(model = ?obj.name, "reconciled InferenceModel"),
                Err(e) => warn!(error = %e, "InferenceModel reconcile failed"),
            }
        })
        .await;
}

async fn reconcile(model: Arc<InferenceModel>, ctx: Arc<Context>) -> Result<Action> {
    let name = model
        .metadata
        .name
        .clone()
        .ok_or(Error::MissingField("metadata.name"))?;
    let ns = model
        .metadata
        .namespace
        .clone()
        .unwrap_or_else(|| "default".to_string());

    // 1. List candidate hosts.
    let host_api: Api<InferenceHost> = Api::all(ctx.client.clone());
    let hosts = host_api.list(&ListParams::default()).await?;

    let mut candidates: Vec<&InferenceHost> = hosts
        .items
        .iter()
        .filter(|h| matches_selector(&h.spec.labels, &model.spec.host_selector))
        .filter(|h| meets_resources(h, model.spec.resource_hints.as_ref()))
        .collect();
    candidates.sort_by_key(|h| h.metadata.name.clone().unwrap_or_default());

    let desired = model.spec.replicas.max(0) as usize;
    let chosen: Vec<&InferenceHost> = candidates.into_iter().take(desired).collect();

    debug!(
        model = %name,
        replicas = desired,
        chosen_count = chosen.len(),
        "model placement"
    );

    // 2. Drive each chosen host's loaded model to match.
    let mut endpoints = Vec::with_capacity(chosen.len());
    let mut ready_count: i32 = 0;

    for host in &chosen {
        let host_name = host.metadata.name.clone().unwrap_or_default();
        let bridge = ctx.bridge(&host.spec.endpoint)?;

        let already_loaded = host
            .status
            .as_ref()
            .and_then(|s| s.current_model.as_deref())
            == Some(model.spec.hf_id.as_str());

        let load_result = if already_loaded {
            Ok(())
        } else {
            bridge
                .load_model(&model.spec.hf_id)
                .await
                .map(|_| ())
                .map_err(Error::Bridge)
        };

        let (ready, error_msg) = match load_result {
            Ok(()) => {
                ready_count += 1;
                (true, None)
            }
            Err(e) => {
                warn!(host = %host_name, error = %e, "load failed");
                (false, Some(e.to_string()))
            }
        };

        endpoints.push(ModelEndpoint {
            host: host_name,
            url: host.spec.endpoint.clone(),
            ready,
            error: error_msg,
        });
    }

    // 3. Reconcile the K8s Service + EndpointSlice that fronts these hosts.
    ensure_service(&ctx, &model, &name, &ns).await?;
    ensure_endpoint_slice(&ctx, &model, &name, &ns, &chosen).await?;

    // 4. Patch the InferenceModel status.
    let phase = if endpoints.is_empty() {
        "Pending"
    } else if ready_count == desired as i32 {
        "Ready"
    } else if ready_count > 0 {
        "Progressing"
    } else {
        "Degraded"
    };

    let status = InferenceModelStatus {
        ready_replicas: ready_count,
        endpoints,
        phase: Some(phase.to_string()),
        last_error: None,
    };

    let model_api: Api<InferenceModel> = Api::namespaced(ctx.client.clone(), &ns);
    model_api
        .patch_status(
            &name,
            &PatchParams::apply("inferenced-operator").force(),
            &Patch::Apply(json!({ "status": status })),
        )
        .await?;

    info!(model = %name, %phase, ready = ready_count, desired, "reconciled");
    Ok(Action::requeue(Duration::from_secs(30)))
}

fn on_error(model: Arc<InferenceModel>, err: &Error, _ctx: Arc<Context>) -> Action {
    error!(model = ?model.metadata.name, error = %err, "model reconcile error");
    Action::requeue(Duration::from_secs(30))
}

fn matches_selector(
    labels: &BTreeMap<String, String>,
    selector: &BTreeMap<String, String>,
) -> bool {
    selector.iter().all(|(k, v)| labels.get(k) == Some(v))
}

fn meets_resources(
    host: &InferenceHost,
    hints: Option<&crate::crds::ResourceHints>,
) -> bool {
    let Some(hints) = hints else {
        return true;
    };
    let Some(min) = hints.min_ram_gib else {
        return true;
    };
    host.status
        .as_ref()
        .and_then(|s| s.free_ram_gib)
        .map(|free| free >= min)
        .unwrap_or(false)
}

const MODEL_PORT: i32 = 11434;

async fn ensure_service(
    ctx: &Arc<Context>,
    model: &Arc<InferenceModel>,
    name: &str,
    ns: &str,
) -> Result<()> {
    let api: Api<Service> = Api::namespaced(ctx.client.clone(), ns);
    let labels = svc_labels(name);
    let svc = Service {
        metadata: ObjectMeta {
            name: Some(name.to_string()),
            namespace: Some(ns.to_string()),
            labels: Some(labels.clone()),
            owner_references: Some(vec![owner_reference(model)?]),
            ..Default::default()
        },
        spec: Some(ServiceSpec {
            type_: Some("ClusterIP".to_string()),
            // selector empty -> EndpointSlice provides the endpoints
            selector: None,
            ports: Some(vec![ServicePort {
                name: Some("http".to_string()),
                port: MODEL_PORT,
                target_port: Some(IntOrString::Int(MODEL_PORT)),
                protocol: Some("TCP".to_string()),
                ..Default::default()
            }]),
            ..Default::default()
        }),
        ..Default::default()
    };
    let pp = PatchParams::apply("inferenced-operator").force();
    api.patch(name, &pp, &Patch::Apply(&svc)).await?;
    Ok(())
}

async fn ensure_endpoint_slice(
    ctx: &Arc<Context>,
    model: &Arc<InferenceModel>,
    name: &str,
    ns: &str,
    chosen: &[&InferenceHost],
) -> Result<()> {
    let api: Api<EndpointSlice> = Api::namespaced(ctx.client.clone(), ns);
    let slice_name = format!("{name}-hosts");
    let mut labels = svc_labels(name);
    labels.insert("kubernetes.io/service-name".to_string(), name.to_string());

    let endpoints: Vec<Endpoint> = chosen
        .iter()
        .filter_map(|h| {
            let url = url::Url::parse(&h.spec.endpoint)?;
            let host = url.host_str()?.to_string();
            Some(Endpoint {
                addresses: vec![host],
                conditions: Some(EndpointConditions {
                    ready: Some(true),
                    serving: Some(true),
                    terminating: Some(false),
                }),
                hostname: h.metadata.name.clone(),
                ..Default::default()
            })
        })
        .collect();

    let slice = EndpointSlice {
        metadata: ObjectMeta {
            name: Some(slice_name.clone()),
            namespace: Some(ns.to_string()),
            labels: Some(labels),
            owner_references: Some(vec![owner_reference(model)?]),
            ..Default::default()
        },
        address_type: "IPv4".to_string(),
        endpoints,
        ports: Some(vec![EndpointPort {
            name: Some("http".to_string()),
            port: Some(MODEL_PORT),
            protocol: Some("TCP".to_string()),
            ..Default::default()
        }]),
    };

    let pp = PatchParams::apply("inferenced-operator").force();
    api.patch(&slice_name, &pp, &Patch::Apply(&slice)).await?;
    Ok(())
}

fn svc_labels(model: &str) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    m.insert("app.kubernetes.io/name".to_string(), "inferenced".to_string());
    m.insert("app.kubernetes.io/managed-by".to_string(), "inferenced-operator".to_string());
    m.insert("inference.dormlab.dev/model".to_string(), model.to_string());
    m
}

fn owner_reference(model: &Arc<InferenceModel>) -> Result<OwnerReference> {
    Ok(OwnerReference {
        api_version: "inference.dormlab.dev/v1alpha1".to_string(),
        kind: "InferenceModel".to_string(),
        name: model
            .metadata
            .name
            .clone()
            .ok_or(Error::MissingField("metadata.name"))?,
        uid: model
            .metadata
            .uid
            .clone()
            .ok_or(Error::MissingField("metadata.uid"))?,
        controller: Some(true),
        block_owner_deletion: Some(true),
    })
}

mod url {
    //! Minimal URL host extraction so we don't pull in the `url` crate
    //! just for parsing the endpoint string.
    pub struct Url {
        host: String,
    }
    impl Url {
        pub fn parse(s: &str) -> Option<Self> {
            let rest = s.split_once("://").map(|(_, r)| r).unwrap_or(s);
            let rest = rest.split_once('/').map(|(h, _)| h).unwrap_or(rest);
            let host = rest.rsplit_once(':').map(|(h, _)| h).unwrap_or(rest);
            if host.is_empty() {
                None
            } else {
                Some(Self {
                    host: host.to_string(),
                })
            }
        }
        pub fn host_str(&self) -> Option<&str> {
            Some(&self.host)
        }
    }
}
