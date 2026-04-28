//! Operator-wide error type. All reconcile errors flow through this.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("kube api: {0}")]
    Kube(#[from] kube::Error),
    #[error("inferenced bridge: {0}")]
    Bridge(#[from] crate::bridge_client::BridgeError),
    #[error("missing field: {0}")]
    MissingField(&'static str),
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, Error>;
