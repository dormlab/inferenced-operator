//! Custom Resource Definitions for the inferenced-operator.
//!
//! Two kinds, both in the `inference.dormlab.dev/v1alpha1` group:
//!
//! - [`InferenceHost`] — declares a macOS host running `inferenced`.
//!   The user (or a future auto-registration script) creates one of
//!   these per host with its Tailscale endpoint and capabilities.
//!
//! - [`InferenceModel`] — declares a model that should be served on
//!   *some* of the registered hosts. The reconciler picks hosts that
//!   match the spec's selector + resource hints, calls each chosen
//!   host's `/admin/models` POST endpoint to load the model, and creates
//!   an `EndpointSlice` so an in-cluster `Service` can route to them.
//!
//! Run the binary with `--print-crds` to dump the YAML manifests for
//! `kubectl apply`.

use kube::CustomResource;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `inference.dormlab.dev/v1alpha1/InferenceHost`
///
/// One per `inferenced` daemon in the fleet. The reconciler uses the
/// `endpoint` to call the daemon's admin API, and matches against the
/// selector labels in `InferenceModel`.
#[derive(CustomResource, Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[kube(
    group = "inference.dormlab.dev",
    version = "v1alpha1",
    kind = "InferenceHost",
    plural = "inferencehosts",
    shortname = "ih",
    namespaced,
    status = "InferenceHostStatus"
)]
#[serde(rename_all = "camelCase")]
pub struct InferenceHostSpec {
    /// HTTP base URL of the inferenced daemon (e.g. `http://100.72.133.26:11434`).
    pub endpoint: String,

    /// Labels used by `InferenceModel.spec.hostSelector` to target this host.
    /// Common keys: `mini`, `region`, `gpu-family`.
    #[serde(default)]
    pub labels: std::collections::BTreeMap<String, String>,

    /// Optional capacity hints. Used for placement decisions; the operator
    /// also queries the daemon's `/admin/info` for live values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capacity: Option<HostCapacity>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HostCapacity {
    /// Total physical memory, GiB.
    pub ram_gib: u32,
    /// SoC marketing name (e.g. "Apple M4 Pro").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_family: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct InferenceHostStatus {
    /// `true` once `/admin/info` has been reached at least once.
    #[serde(default)]
    pub reachable: bool,
    /// Free RAM at last probe, GiB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub free_ram_gib: Option<u32>,
    /// Currently loaded model id (empty if none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_model: Option<String>,
    /// Last time the operator successfully reconciled this host. RFC3339.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_observed: Option<String>,
    /// Last reconcile error (if any).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

/// `inference.dormlab.dev/v1alpha1/InferenceModel`
///
/// A model the cluster wants to serve. The reconciler picks compatible
/// `InferenceHost`s, instructs them to load the model via the admin API,
/// and exposes the result as a Kubernetes `Service` named after the
/// `InferenceModel`.
#[derive(CustomResource, Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[kube(
    group = "inference.dormlab.dev",
    version = "v1alpha1",
    kind = "InferenceModel",
    plural = "inferencemodels",
    shortname = "im",
    namespaced,
    status = "InferenceModelStatus",
    printcolumn = r#"{"name":"Model", "type":"string", "jsonPath":".spec.hfId"}"#,
    printcolumn = r#"{"name":"Replicas", "type":"integer", "jsonPath":".spec.replicas"}"#,
    printcolumn = r#"{"name":"Ready", "type":"integer", "jsonPath":".status.readyReplicas"}"#,
    printcolumn = r#"{"name":"Age", "type":"date", "jsonPath":".metadata.creationTimestamp"}"#
)]
#[serde(rename_all = "camelCase")]
pub struct InferenceModelSpec {
    /// HuggingFace model id, e.g. `mlx-community/Qwen2.5-3B-Instruct-4bit`.
    /// Passed to the daemon's `/admin/models` POST as the `id` field.
    pub hf_id: String,

    /// Desired number of hosts running this model. The reconciler will
    /// attempt to converge by loading on additional hosts (or unloading)
    /// to match. Defaults to 1.
    #[serde(default = "default_replicas")]
    pub replicas: i32,

    /// Match `InferenceHost.spec.labels`. Empty = any host.
    #[serde(default)]
    pub host_selector: std::collections::BTreeMap<String, String>,

    /// Placement hints. The operator skips hosts whose live free RAM is
    /// below `min_ram_gib`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_hints: Option<ResourceHints>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ResourceHints {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_ram_gib: Option<u32>,
}

fn default_replicas() -> i32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct InferenceModelStatus {
    /// Number of hosts currently serving this model and reachable.
    #[serde(default)]
    pub ready_replicas: i32,
    /// Per-host status. Indexed by `InferenceHost` name.
    #[serde(default)]
    pub endpoints: Vec<ModelEndpoint>,
    /// Top-level human-readable phase. One of: Pending, Progressing, Ready, Degraded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    /// Last reconcile error (if any).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ModelEndpoint {
    pub host: String,
    pub url: String,
    pub ready: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}
