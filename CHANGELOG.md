# Changelog

## [Unreleased]

## [0.1.0] - initial release

### Added
- `InferenceHost` and `InferenceModel` CRDs in the
  `inference.dormlab.dev/v1alpha1` API group.
- Two reconcilers (kube-rs `Controller`):
  - **Host reconciler**: probes each daemon's `/admin/info`, mirrors the
    state into `InferenceHost.status`.
  - **Model reconciler**: matches models to hosts via label selector +
    free-RAM hints, calls `POST /admin/models` to load, creates a
    `Service` + `EndpointSlice` per model, updates
    `InferenceModel.status.{phase, readyReplicas, endpoints}`.
- HTTP client for the `inferenced` admin API (`bridge_client.rs`).
- `--print-crds` flag to dump CRD YAML for `kubectl apply`.
- Helm chart at `charts/inferenced-operator/` with CRD installation,
  RBAC, ServiceAccount, Deployment.
- Multi-stage Dockerfile (distroless final image).
- Examples for `InferenceHost` and `InferenceModel`.
