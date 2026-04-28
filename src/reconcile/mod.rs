//! Controller wiring for the InferenceModel + InferenceHost reconcilers.
//!
//! Each kind has its own [`kube::runtime::Controller`], sharing a common
//! [`Context`]. Errors are converted to [`crate::error::Error`] and surface
//! in the resource's `status.lastError`.

pub mod host;
pub mod model;

use std::sync::Arc;

use kube::Client;

use crate::bridge_client::BridgeClient;

/// Shared state passed to every reconcile call.
#[derive(Clone)]
pub struct Context {
    /// Kubernetes API client.
    pub client: Client,
}

impl Context {
    pub fn new(client: Client) -> Arc<Self> {
        Arc::new(Self { client })
    }

    /// Build a fresh `BridgeClient` for a host endpoint.
    pub fn bridge(&self, endpoint: &str) -> Result<BridgeClient, crate::error::Error> {
        BridgeClient::new(endpoint).map_err(crate::error::Error::Bridge)
    }
}
