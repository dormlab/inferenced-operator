//! `inferenced-operator` — Kubernetes operator for `inferenced` daemons.
//!
//! Runs two reconcile controllers in parallel:
//!
//! - [`reconcile::host`] — keeps `InferenceHost.status` in sync with the
//!   live state reported by each daemon's `/admin/info`.
//! - [`reconcile::model`] — for each `InferenceModel`, picks compatible
//!   hosts, asks them to load the model via `POST /admin/models`, and
//!   creates a `Service` + `EndpointSlice` so cluster pods can call
//!   `<model>.<namespace>.svc.cluster.local:11434`.
//!
//! `--print-crds` dumps the YAML manifests for `kubectl apply -f -` (used
//! by the Helm chart and the install instructions in `docs/install.md`).

use anyhow::Result;
use clap::Parser;
use kube::CustomResourceExt;
use tracing::{error, info};

mod bridge_client;
mod crds;
mod error;
mod reconcile;

use crds::{InferenceHost, InferenceModel};

#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
struct Args {
    /// Print the CRD YAML manifests to stdout and exit. Suitable for
    /// `kubectl apply -f -`.
    #[arg(long)]
    print_crds: bool,
}

#[tokio::main(flavor = "multi_thread", worker_threads = 4)]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "inferenced_operator=info,kube=warn".into()),
        )
        .compact()
        .init();

    let args = Args::parse();

    if args.print_crds {
        let mut out = String::new();
        out.push_str(&serde_yaml::to_string(&InferenceHost::crd())?);
        out.push_str("---\n");
        out.push_str(&serde_yaml::to_string(&InferenceModel::crd())?);
        print!("{out}");
        return Ok(());
    }

    info!("starting inferenced-operator");

    let client = kube::Client::try_default().await?;
    let host_client = client.clone();
    let model_client = client.clone();

    let host_task = tokio::spawn(async move {
        reconcile::host::run(host_client).await;
    });
    let model_task = tokio::spawn(async move {
        reconcile::model::run(model_client).await;
    });

    tokio::select! {
        _ = tokio::signal::ctrl_c() => info!("ctrl-c, shutting down"),
        r = host_task => {
            if let Err(e) = r {
                error!(error = %e, "host controller panicked");
            }
        }
        r = model_task => {
            if let Err(e) = r {
                error!(error = %e, "model controller panicked");
            }
        }
    }

    Ok(())
}
