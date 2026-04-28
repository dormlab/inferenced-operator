# Architecture

`inferenced-operator` is a small Rust controller built with
[`kube-rs`](https://kube.rs/) that turns a fleet of [`inferenced`](https://github.com/dormlab/inferenced)
daemons into a first-class part of a Kubernetes cluster.

## Domain model

The operator owns one CRD group: `inference.dormlab.dev/v1alpha1`.

### `InferenceHost`

One per macOS host in the fleet. Declarative — the user (or a future
self-registration mechanism) creates one `InferenceHost` per `inferenced`
daemon. The operator only **observes** these resources; it doesn't
modify the host.

```yaml
apiVersion: inference.dormlab.dev/v1alpha1
kind: InferenceHost
metadata:
  name: amelia
  namespace: inferenced
spec:
  endpoint: http://100.102.119.75:11434
  labels:
    mini: amelia
    gpu-family: m4
  capacity:
    ramGib: 16
status:
  reachable: true
  freeRamGib: 6
  currentModel: mlx-community/Qwen2.5-3B-Instruct-4bit
  lastObserved: "2026-04-28T03:14:15Z"
```

### `InferenceModel`

One per model the cluster should serve. The operator decides where it
runs, drives the daemons to load it, and exposes the result as a `Service`.

```yaml
apiVersion: inference.dormlab.dev/v1alpha1
kind: InferenceModel
metadata:
  name: qwen-3b
  namespace: inferenced
spec:
  hfId: mlx-community/Qwen2.5-3B-Instruct-4bit
  replicas: 2
  hostSelector:
    gpu-family: m4
  resourceHints:
    minRamGiB: 4
status:
  readyReplicas: 2
  phase: Ready
  endpoints:
    - host: amelia
      url: http://100.102.119.75:11434
      ready: true
    - host: lexie
      url: http://100.77.36.51:11434
      ready: true
```

## Reconcile loops

Two controllers run in parallel, each with its own reconcile function.

### Host reconciler — `src/reconcile/host.rs`

Triggered: on `InferenceHost` create/update/delete, plus a 30 s requeue.

For each `InferenceHost`:

1. Open an HTTP client targeting `spec.endpoint`.
2. `GET /admin/info` — pulls live host stats from the daemon.
3. Patch `status.{reachable, freeRamGib, currentModel, lastObserved, lastError}`.

Pure observation. No side effects on the host.

### Model reconciler — `src/reconcile/model.rs`

Triggered: on `InferenceModel` create/update/delete, plus a 30 s requeue. (The host reconciler doesn't trigger this directly today; new host arrivals are picked up on the next periodic requeue. v0.2 will add an `InferenceHost` watch into the model reconciler for instant placement.)

For each `InferenceModel`:

1. List all `InferenceHost`s.
2. Filter:
   - Drop hosts whose `spec.labels` don't match `model.spec.hostSelector`.
   - Drop hosts whose `status.freeRamGib` is below `model.spec.resourceHints.minRamGiB`.
3. Sort lexicographically by host name (deterministic, idempotent).
4. Pick the first `replicas` survivors.
5. For each chosen host:
   - If `status.currentModel == spec.hfId`, skip — already loaded.
   - Else `POST /admin/models {id: hfId}` on the daemon.
6. Owner-referenced `Service` named after the model is created/patched. Selector is empty — endpoints come from the slice.
7. Owner-referenced `EndpointSlice` named `<model>-hosts` is created/patched, listing the chosen hosts as backends.
8. Patch `status.{readyReplicas, endpoints, phase}`.

Phase transitions:

| | |
|---|---|
| `Pending` | No candidate hosts matched yet. |
| `Progressing` | Some replicas ready, some still loading or failed. |
| `Ready` | `readyReplicas == replicas`. |
| `Degraded` | All hosts failed to load. |

## Service routing

The `Service` the operator creates is `type: ClusterIP` with no selector.
Endpoints come from the `EndpointSlice` it manages directly. The endpoint
addresses are parsed out of each chosen `InferenceHost.spec.endpoint`
(typically a Tailscale `100.x.x.x` IP). Cluster pods on Tailscale-aware
networks resolve `<model>.<namespace>.svc` and connect to a daemon over
the host's tailnet IP.

If your cluster pods aren't on the tailnet, you can either:

- Run a Tailscale subnet router or sidecar in the cluster, or
- Replace the operator-managed `Service` with one of `type: ExternalName`
  pointing at a stable DNS name fronting the daemons.

## Why kube-rs and not kubebuilder?

- Single binary, ~5 MB stripped.
- Same Rust ecosystem as `inferenced` itself; we share `reqwest`, `tokio`, `serde`, etc.
- The `Controller` runtime in kube-rs handles the heavy lifting: requeues, error backoff, leader election, `OwnerReference` GC.

## Roadmap

### v0.2 — host-event-driven model reconcile

Today the model reconciler runs on a 30 s timer. The next version will
add a watcher on `InferenceHost` that triggers all matching
`InferenceModel`s on host status changes (e.g. a host goes `reachable: false`
should immediately move that endpoint to `ready: false`).

### v0.2 — leader election

For cluster HA, switch to `kube::runtime::leader_election`. Single-replica
operator is fine for homelab; production deployments will want this.

### v0.3 — webhook validation

Add an admission webhook that rejects:

- `InferenceModel.spec.replicas < 0`
- `InferenceModel.spec.hfId` containing whitespace or path-traversal sequences
- Conflicting `InferenceHost.spec.endpoint`s pointing at the same host.

Currently the controller silently ignores these and the resource just
stays `Pending`/`Degraded`.

### v0.3 — Prometheus metrics

The operator already wires `prometheus` into `Cargo.toml` but doesn't yet
emit metrics. Planned:

- `inferenced_operator_reconcile_total{kind, outcome}`
- `inferenced_operator_host_probe_duration_seconds{host, outcome}` (histogram)
- `inferenced_operator_model_replicas{model, status}` (gauge)

### v0.4 — auto-registration of `InferenceHost`

The daemon can self-register by `POST`ing to the operator's bootstrap
endpoint at startup, removing the manual `kubectl apply -f host-*.yaml` step.
Requires mutual auth or a join token. Listed here as future work because
it changes the security boundary materially.
