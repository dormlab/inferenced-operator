# Troubleshooting

## `InferenceHost` stays `reachable: false`

The operator can't talk to the daemon's `/admin/info` endpoint.

```sh
kubectl get ih amelia -o yaml | yq .status
# reachable: false
# lastError: "..."
```

Common causes:

- **Daemon not running.** `ssh` to the host and check `launchctl print system/dev.dormlab.inferenced` or whatever your label is.
- **Wrong endpoint.** `spec.endpoint` must be the daemon's HTTP base URL, not its admin route. `http://100.72.133.26:11434` is correct; `http://100.72.133.26:11434/admin/info` is not.
- **Network unreachable.** From the operator pod: `kubectl debug -n inferenced deploy/inferenced-operator -it --image=alpine -- wget -qO- http://100.72.133.26:11434/admin/info`. If this fails, the cluster network can't reach the daemon. On a Tailscale-in-VM cluster, ensure the operator pod has a Tailscale IP.
- **Source CIDR rejection.** The daemon's `--allow-cidrs` doesn't include the operator pod's source IP. Either widen the daemon's allow-list, or run the cluster on Tailscale so the pod's source falls inside `100.64.0.0/10`.

## `InferenceModel` stays `Pending` forever

No host matched `spec.hostSelector` + `resourceHints`.

```sh
kubectl get im qwen-3b -o yaml | yq .status
# phase: Pending
# readyReplicas: 0
# endpoints: []
```

Run:

```sh
kubectl get ih -A -o json | jq '.items[] | {name: .metadata.name, labels: .spec.labels, free_ram: .status.freeRamGib}'
```

If no host's labels match, fix one or the other. If `freeRamGib` is `null`,
the host hasn't been probed yet — wait 30 s for the next reconcile.

## `InferenceModel` is `Degraded`

All chosen hosts failed to load the model.

```sh
kubectl get im qwen-3b -o yaml | yq '.status.endpoints[]'
# - host: amelia
#   url: http://100.102.119.75:11434
#   ready: false
#   error: "non-success 500 from .../admin/models: load failed: ..."
```

The error string comes from the daemon. Common reasons:

- **HuggingFace download blocked.** First-time loads pull a few GB. Watch the daemon's stdout (`tail -f /var/log/inferenced.log`).
- **Out of disk.** Models live in `~/.cache/huggingface/`. Big models + small disk = no.
- **Out of RAM.** A 7B model with active KV cache can OOM a 16 GB host. Pick a smaller model or lower `--max-tokens`.
- **`mlx_lm.server` crashed.** The daemon's supervisor will respawn with backoff; logs show why.

## Endpoints don't show up in the in-cluster `Service`

```sh
kubectl get svc -n inferenced qwen-3b
kubectl get endpointslice -n inferenced -l kubernetes.io/service-name=qwen-3b
```

If the slice is empty:

- The model is `Pending`/`Degraded`. Fix the underlying issue first.
- The model is `Ready` but slice is empty. Check the operator log:
  ```sh
  kubectl logs -n inferenced deploy/inferenced-operator | grep ensure_endpoint_slice
  ```
  RBAC is the most common culprit — make sure the chart granted
  `discovery.k8s.io/endpointslices` (it does by default; check your overrides).

## `403 source not allowed` from the daemon

The operator pod's source IP isn't in the daemon's `--allow-cidrs`. Either:

- Run the cluster on Tailscale so pods get a `100.x.x.x` source, or
- Widen the daemon's allow-list to include the cluster's pod CIDR (e.g.,
  `--allow-cidrs 100.64.0.0/10,fd7a:115c:a1e0::/48,127.0.0.0/8,::1/128,10.42.0.0/16`).

## CRDs failed to install via Helm

Helm can be timid about CRDs. If `helm install` skipped them:

```sh
kubectl apply -f crds/
helm upgrade inferenced-operator oci://ghcr.io/dormlab/charts/inferenced-operator -n inferenced
```

To manage CRDs out-of-band entirely, install with `--set installCRDs=false`.

## Operator pod CrashLoopBackOff

```sh
kubectl logs -n inferenced deploy/inferenced-operator
```

The most common log signature is:

```
Error: Kube(Auth(...))
```

The ServiceAccount can't reach the API. Check:

- The chart actually created `ClusterRole` + `ClusterRoleBinding`.
  ```sh
  kubectl get clusterrole inferenced-operator
  kubectl get clusterrolebinding inferenced-operator
  ```
- The pod is using the right ServiceAccount.
  ```sh
  kubectl get deploy -n inferenced inferenced-operator -o jsonpath='{.spec.template.spec.serviceAccountName}'
  ```

## I want to start over

```sh
helm uninstall inferenced-operator -n inferenced
kubectl delete crd inferencehosts.inference.dormlab.dev
kubectl delete crd inferencemodels.inference.dormlab.dev
```
