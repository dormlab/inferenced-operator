# Contributing

Thanks for your interest! See [`docs/development.md`](./docs/development.md) for the full layout, conventions, and "where to extend" guide.

## Quick start

```sh
git clone https://github.com/dormlab/inferenced-operator
cd inferenced-operator
cargo test
cargo run                       # runs against your current kubeconfig
```

## Pull request checklist

- [ ] `cargo fmt` clean
- [ ] `cargo clippy --all-targets -- -D warnings` clean
- [ ] `cargo test` passes
- [ ] Changed CRDs? Re-run `cargo run -- --print-crds` and update both `crds/` and `charts/inferenced-operator/crds/`.
- [ ] Changed CRD shape? `docs/crds.md` updated.
- [ ] Changed reconcile behavior? `docs/architecture.md` updated.
- [ ] Entry added to `[Unreleased]` in `CHANGELOG.md`.

## License

By contributing you agree that your work is licensed under the project's MIT License.
