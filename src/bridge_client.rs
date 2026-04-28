//! HTTP client for the `inferenced` admin API.
//!
//! Exposes typed methods for each admin route. Mirrors the schema of
//! `inferenced::admin::{HostInfo, ModelEntry, LoadRequest}`.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum BridgeError {
    #[error("network error: {0}")]
    Network(#[from] reqwest::Error),
    #[error("non-success {status} from {url}: {body}")]
    HttpStatus {
        status: u16,
        url: String,
        body: String,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct HostInfo {
    pub hostname: String,
    pub memory_total_bytes: u64,
    pub memory_free_bytes: u64,
    pub cpu_brand: String,
    pub cpu_cores: u32,
    pub current_model: String,
    pub version: String,
    pub timestamp: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ModelEntry {
    pub id: String,
    pub backend_port: u16,
}

#[derive(Debug, Clone, Serialize)]
pub struct LoadRequest<'a> {
    pub id: &'a str,
}

#[derive(Debug, Clone)]
pub struct BridgeClient {
    http: reqwest::Client,
    base: String,
}

impl BridgeClient {
    /// Create a client targeting `base` (e.g. `http://100.72.133.26:11434`).
    pub fn new(base: impl Into<String>) -> Result<Self, BridgeError> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()?;
        Ok(Self {
            http,
            base: base.into(),
        })
    }

    /// `GET /admin/info`
    pub async fn info(&self) -> Result<HostInfo, BridgeError> {
        let url = format!("{}/admin/info", self.base);
        let r = self.http.get(&url).send().await?;
        check(r, &url).await?.json().await.map_err(Into::into)
    }

    /// `GET /admin/models`
    pub async fn list_models(&self) -> Result<Vec<ModelEntry>, BridgeError> {
        let url = format!("{}/admin/models", self.base);
        let r = self.http.get(&url).send().await?;
        check(r, &url).await?.json().await.map_err(Into::into)
    }

    /// `POST /admin/models { id }`
    pub async fn load_model(&self, id: &str) -> Result<ModelEntry, BridgeError> {
        let url = format!("{}/admin/models", self.base);
        let r = self
            .http
            .post(&url)
            .json(&LoadRequest { id })
            .send()
            .await?;
        check(r, &url).await?.json().await.map_err(Into::into)
    }

    /// `DELETE /admin/models/{id}`
    pub async fn unload_model(&self, id: &str) -> Result<(), BridgeError> {
        let url = format!("{}/admin/models/{}", self.base, urlencode(id));
        let r = self.http.delete(&url).send().await?;
        check(r, &url).await?;
        Ok(())
    }
}

async fn check(r: reqwest::Response, url: &str) -> Result<reqwest::Response, BridgeError> {
    if r.status().is_success() {
        Ok(r)
    } else {
        Err(BridgeError::HttpStatus {
            status: r.status().as_u16(),
            url: url.to_string(),
            body: r.text().await.unwrap_or_default(),
        })
    }
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .flat_map(|b| {
            let c = b as char;
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~') {
                vec![c]
            } else {
                let upper = format!("%{b:02X}");
                upper.chars().collect()
            }
        })
        .collect()
}
