# CRD Reference

Both kinds live in the API group `inference.dormlab.dev`, version
`v1alpha1`, and are namespace-scoped. Run
`./inferenced-operator --print-crds` to dump the canonical schemas
generated from the Rust types.

## `InferenceHost`

Declares one `inferenced` daemon. Short name: `ih`.

### Spec

| Field | Type | Required | Description |
|---|---|---|---|
| `endpoint` | string | yes | HTTP base URL (e.g. `http://100.72.133.26:11434`). The operator calls `<endpoint>/admin/info` and friends. |
| `labels` | `map[string]string` | no | Free-form labels. `InferenceModel.spec.hostSelector` matches against these. |
| `capacity.ramGib` | `uint32` | no | Total physical memory (advertised). Used as a sanity hint; the live value comes from the daemon's `/admin/info`. |
| `capacity.gpuFamily` | string | no | SoC marketing name, e.g. `"Apple M4 Pro"`. |

### Status

| Field | Description |
|---|---|
| `reachable` | `true` after the operator has successfully called `/admin/info` at least once. |
| `freeRamGib` | Most-recent free RAM, GiB. |
| `currentModel` | HuggingFace ID currently loaded on the daemon, or empty. |
| `lastObserved` | RFC3339 timestamp of last successful probe. |
| `lastError` | Most-recent reconcile error string, if any. |

### Example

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
    region: nyc
  capacity:
    ramGib: 16
    gpuFamily: Apple M4
```

## `InferenceModel`

Declares a model the cluster should serve. Short name: `im`.

### Spec

| Field | Type | Required | Default | Description |
|---|---|---|---|---|
| `hfId` | string | yes |  | HuggingFace model id, e.g. `mlx-community/Qwen2.5-3B-Instruct-4bit`. Passed verbatim to `mlx_lm.server`. |
| `replicas` | int32 | no | `1` | Desired host count for this model. |
| `hostSelector` | `map[string]string` | no | `{}` | Label match against `InferenceHost.spec.labels`. Empty matches any. |
| `resourceHints.minRamGiB` | `uint32` | no | unset | Hosts with `status.freeRamGib < minRamGiB` are excluded. |

### Status

| Field | Description |
|---|---|
| `phase` | `Pending`, `Progressing`, `Ready`, or `Degraded`. |
| `readyReplicas` | Count of hosts that returned 2xx from the load API. |
| `endpoints` | Per-host status. Each entry: `{host, url, ready, error}`. |
| `lastError` | Most-recent reconcile error string, if any. |

### Side-effects

When an `InferenceModel` is created, the operator also creates (with
`OwnerReference`s pointing back to the model so that deleting the model
deletes both):

1. A `Service` named `<model>` with `port: 11434, type: ClusterIP, selector: {}`.
2. An `EndpointSlice` named `<model>-hosts` listing the chosen hosts as backends.

This makes `<model>.<namespace>.svc.cluster.local:11434` resolve to the
fleet, with kube-proxy load-balancing requests across the chosen daemons.

### Example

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
```

## kubectl tips

```sh
kubectl get ih -A                           # list all hosts
kubectl get im -A                           # list all models
kubectl get ih amelia -o json | jq .status  # detailed host state
kubectl describe im qwen-3b                 # events + status

# Watch a model converge.
kubectl get im qwen-3b -w
```
