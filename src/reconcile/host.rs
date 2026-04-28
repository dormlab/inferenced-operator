//! Reconciler for `InferenceHost`.
//!
//! On every reconcile we:
//!
//! 1. Probe the daemon's `/admin/info` endpoint.
//! 2. Update the resource's status with `reachable`, `freeRamGib`, and
//!    `currentModel`.
//!
//! The reconciler is purely observational — it doesn't push any state to
//! the host. Model placement happens in the [`super::model`] reconciler.

use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use futures::StreamExt;
use kube::{
    Api,
    api::{Patch, PatchParams},
    runtime::{
        Controller,
        controller::Action,
        watcher::Config,
    },
};
use serde_json::json;
use tracing::{error, info, warn};

use crate::crds::{InferenceHost, InferenceHostStatus};
use crate::error::{Error, Result};
use crate::reconcile::Context;

pub async fn run(client: kube::Client) {
    let api: Api<InferenceHost> = Api::all(client.clone());
    let ctx = Context::new(client);

    Controller::new(api, Config::default().any_semantic())
        .run(reconcile, on_error, ctx)
        .for_each(|res| async move {
            match res {
                Ok((obj, _)) => info!(host = ?obj.name, "reconciled InferenceHost"),
                Err(e) => warn!(error = %e, "InferenceHost reconcile failed"),
            }
        })
        .await;
}

async fn reconcile(host: Arc<InferenceHost>, ctx: Arc<Context>) -> Result<Action> {
    let name = host
        .metadata
        .name
        .clone()
        .ok_or(Error::MissingField("metadata.name"))?;
    let ns = host
        .metadata
        .namespace
        .clone()
        .unwrap_or_else(|| "default".to_string());

    let bridge = ctx.bridge(&host.spec.endpoint)?;

    let status = match bridge.info().await {
        Ok(info) => InferenceHostStatus {
            reachable: true,
            free_ram_gib: Some((info.memory_free_bytes / (1 << 30)) as u32),
            current_model: Some(info.current_model),
            last_observed: Some(Utc::now().to_rfc3339()),
            last_error: None,
        },
        Err(e) => {
            warn!(host = %name, error = %e, "host probe failed");
            InferenceHostStatus {
                reachable: false,
                free_ram_gib: None,
                current_model: None,
                last_observed: Some(Utc::now().to_rfc3339()),
                last_error: Some(e.to_string()),
            }
        }
    };

    let api: Api<InferenceHost> = Api::namespaced(ctx.client.clone(), &ns);
    let patch = json!({ "status": status });
    api.patch_status(
        &name,
        &PatchParams::apply("inferenced-operator").force(),
        &Patch::Apply(patch),
    )
    .await?;

    // Re-probe every 30s (or sooner via the watcher).
    Ok(Action::requeue(Duration::from_secs(30)))
}

fn on_error(host: Arc<InferenceHost>, err: &Error, _ctx: Arc<Context>) -> Action {
    error!(host = ?host.metadata.name, error = %err, "host reconcile error");
    Action::requeue(Duration::from_secs(30))
}
