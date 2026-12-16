# Aster identity simulation example

Native DevSpace project for the full development identity chain on a throwaway
minikube cluster: **Authentik -> Aster -> StarRocks -> Polaris/RustFS**.

- `devspace.yaml` — deployments, deployment order, readiness waits and `dev`
  config. Start it with the native `devspace deploy`, or from the repository
  root with the templated recipe `just stack-up sim`; remove it with
  `devspace purge` / `just stack-down sim`.
- `k8s/` — namespaces, Authentik, Polaris/RustFS, Trino + TPC-H seed,
  StarRocks, catalog initialization and Aster manifests.
- [Getting started](../../docs/getting-started.md) — the full walkthrough,
  components table, Authentik setup, Alice's grant patch, port-forwards and
  browser/API verification.

## Quick start

From the repository root, after `direnv allow` (approve `.envrc`; direnv loads
`devenv`, or use `devenv shell`):

```sh
just getting-started    # minikube + image build + devspace deploy + setup + e2e
```

The stack stays running; expose the UI with `just sim-tunnel` and open
`http://127.0.0.1:8080` (`alice` / `sim-alice-password`).

Native DevSpace commands from this directory are supported after
`just minikube-start && just build-minikube`:

```sh
cd examples/starrocks-authentik-polaris
devspace deploy
devspace purge
```

These manifests contain development credentials and use an in-memory Polaris
metastore with static RustFS keys. Do not reuse this stack or expose its ports
beyond a disposable development host. For a clean reset, delete the minikube
profile with `just minikube-delete` after inspecting any data you want to keep.
