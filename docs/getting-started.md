# Getting started with Aster

This guide takes a clean checkout to the live identity example:

**Authentik -> Aster -> StarRocks -> Polaris/RustFS**

The example lives in
[`examples/starrocks-authentik-polaris/`](../examples/starrocks-authentik-polaris/README.md)
and is a native DevSpace project (`devspace.yaml` plus `k8s/` manifests). The
repository environment uses `direnv` + `devenv` (`.envrc` runs `use devenv`),
and the root `justfile` templates the native DevSpace commands with the
selected kube context.

The lighter paths in [deployment](deploy.md) stay available: a bare mock server
for UI work, Compose for server/controller/PostgreSQL/Valkey/Keycloak, and the
full local stack with Trino, Spark and StarRocks. This guide covers only the
identity-simulation example.

## Prerequisites

- Nix, `direnv` and `devenv`. From the repository root run `direnv allow` once
  to approve `.envrc`; the direnv shell hook then loads `devenv`. Shells without
  direnv can use `devenv shell` instead.
- A container engine supported by minikube (rootless Podman or Docker).
- Loopback ports `8080` (Aster) and `19000` (Authentik) available.
- At least 5 GiB free in the minikube storage filesystem: StarRocks FE refuses
  to start its metadata directory with less headroom by default.
- `127-0-0-1.sslip.io` must resolve to `127.0.0.1` on the host and browser.
  The example uses that one hostname for the Authentik issuer in the browser,
  Aster, StarRocks and Polaris. Check with `getent hosts 127-0-0-1.sslip.io`.
- The example pins the Authentik Service ClusterIP `10.106.53.228` for its
  pod `hostAliases`; use the fresh `aster` minikube profile (or ensure that
  address is free in the cluster's service CIDR).
- The example defaults to 12 CPUs and 64 GiB of minikube memory. Override with
  `ASTER_STACK_CPUS` and `ASTER_STACK_MEMORY` if the host needs smaller values.

## Single command

After `direnv allow`, the complete walkthrough is one command:

```sh
just getting-started
```

`getting-started` runs these recipes in order:

1. `just stack-bootstrap sim` starts the `aster` minikube profile, builds and
   side-loads `aster-server:local`, runs `just stack-up sim` (which templates
   `cd examples/starrocks-authentik-polaris && devspace deploy --kube-context
   aster`), and prints `just sim-status`. The DevSpace deploy pipeline waits
   for Authentik, Polaris/RustFS, Trino/TPC-H seeding, StarRocks, catalog
   initialization and Aster.
2. `just sim-setup` creates the Authentik client/user and patches Alice's
   engine grant.
3. `just sim-e2e` starts temporary recipe-owned loopback forwards, runs the
   real Authentik browser login and the StarRocks -> Polaris query, then exits.

The stack stays running after the command. To use the browser interactively,
run `just sim-tunnel` and open `http://127.0.0.1:8080`.

## Native DevSpace commands

The example directory is a complete DevSpace project. Its native commands are:

```sh
cd examples/starrocks-authentik-polaris
devspace deploy
devspace purge
```

The root `justfile` templates those commands with the explicit context, so from
the repository root the equivalents are:

```sh
just stack-up sim
just stack-down sim
```

The example's deploy pipeline waits for each component's readiness. If you run
the native `devspace deploy` directly, run `just minikube-start && just
build-minikube` first and ensure the active context is `aster` (or pass
`--kube-context aster`). `just stack-bootstrap sim` adds the minikube start and
image build before the templated deploy; `just getting-started` adds the
Authentik setup and browser gate on top.

## What gets deployed

| Component | Namespace | Purpose |
|---|---|---|
| [Authentik](../examples/starrocks-authentik-polaris/k8s/authentik.yaml) | `authentik` | OIDC issuer; `tests/authentik-sim-setup.py` creates the `aster` client, group and Alice |
| [Aster](../examples/starrocks-authentik-polaris/k8s/aster.yaml) | `aster` | Server with PostgreSQL metadata and Valkey session state; protected StarRocks binding |
| [StarRocks](../examples/starrocks-authentik-polaris/k8s/starrocks.yaml) | `starrocks` | Single-node FE/BE query engine over its HTTP SQL API; JWT security integration validates the Authentik token |
| [Polaris + RustFS](../examples/starrocks-authentik-polaris/k8s/polaris.yaml) | `polaris` | Iceberg REST catalog and S3-compatible storage for `polaris.sales` |
| [Trino + TPC-H seed](../examples/starrocks-authentik-polaris/k8s/tpch.yaml) | `trino` / `polaris` | Seed writer only; creates the eight TPC-H tables in `polaris.sales` |
| [Catalog init](../examples/starrocks-authentik-polaris/k8s/catalog-init.yaml) | `starrocks` | Creates the StarRocks JWT integration and external `polaris` catalog, then switches it to JWT |

The example is development-only: it contains inline credentials, an in-memory
Polaris metastore and static RustFS keys. Per-user data authorization is
delegated to Polaris with `catalog.access.control=allowall` plus public catalog
USAGE; the Aster grant gates engine admission, not table-level policy.

## Manual walkthrough

The steps below are what `just getting-started` runs. Use them when you want to
inspect each phase or operate the native DevSpace project directly.

### Step 1: Start the cluster and deploy with DevSpace

```sh
direnv allow
just minikube-start
just build-minikube
just stack-up sim        # cd examples/starrocks-authentik-polaris && devspace deploy
```

The first run pulls upstream images and waits for Authentik, Polaris/RustFS,
Trino/TPC-H seeding, StarRocks, catalog initialization and Aster, so allow
several minutes. Check pod state with `just sim-status` (or `just stack-status`
for the generic stack profile).

### Step 2: Create the Authentik client and Alice's grant

```sh
just sim-setup
```

This recipe starts a temporary loopback port-forward to Authentik (reusing an
existing one if it answers), runs `tests/authentik-sim-setup.py` (creating group
`aster-editors`, user `alice`, the `aster` OAuth2 provider/client and claims),
prints Alice's UUID, patches `ASTER_GRANTS` on the `aster-server` deployment
with `alice:starrocks,<alice-uuid>:starrocks`, and waits for the pod rollout.
The script is idempotent; rerunning it refreshes the provider/client and grant.

The setup script and manifests contain the simulation's fixed development
credentials. Do not reuse them on a shared cluster or expose the ports beyond a
disposable development host.

### Step 3: Forward the UI and sign in

Leave this command running in its own terminal:

```sh
just sim-tunnel
```

It forwards both loopback endpoints:

- Aster UI: `http://127.0.0.1:8080`
- Authentik issuer: `http://127-0-0-1.sslip.io:19000`

Open **exactly** `http://127.0.0.1:8080` (not `http://localhost:8080`; the
OIDC binding cookie is host-only and the configured callback is `127.0.0.1`).
Sign in as `alice` / `sim-alice-password`.

In the notebook toolbar select `Compute: starrocks` and `Data: polaris`, then
run:

```sql
SELECT COUNT(*) AS n FROM polaris.sales.orders;
```

The query returns `15000`. The query path is:

1. Aster validates the browser session and its protected StarRocks binding.
2. Aster forwards Alice's Authentik access token to StarRocks over the protected
   FE HTTP SQL API binding.
3. StarRocks validates the token against Authentik's JWKS and its `aster_jwt`
   security integration, then uses the same user token for the `polaris`
   Iceberg catalog.
4. Polaris answers the Iceberg REST metadata request and RustFS serves the
   object data for `polaris.sales.orders`.

If the browser runs on another machine, forward both ports to that machine's
loopback (for example `ssh -N -L 127.0.0.1:8080:127.0.0.1:8080 -L
127.0.0.1:19000:127.0.0.1:19000 <aster-host>`) and ensure the browser resolves
`127-0-0-1.sslip.io` to loopback.

### Step 4: Run the scripted browser gate

```sh
just sim-e2e
```

This runs `tests/aster-sim-login.py` with the Playwright/Chromium packages from
`devenv`. It starts its own temporary loopback forwards for the selected
context and removes them on exit; if ports `8080` or `19000` are already in use
(for example by `just sim-tunnel`), it fails before running the gate. It signs
in to Authentik as Alice and posts the same StarRocks/Polaris query from the
authenticated browser context. It prints the JSON response with
`rows: [[15000]]`, writes a screenshot to `/tmp/aster-sim-ui.png`, and ends with
`aster-sim-login OK`.

## Stop, reset and inspect

- Stop the tunnels with Ctrl-C in the `just sim-tunnel` terminal.
- Remove the example's DevSpace resources with `just stack-down sim` (or
  `devspace purge` from the example directory).
- For a guaranteed clean database and identity state, delete the disposable
  minikube profile with `just minikube-delete`. This removes the profile,
  containers and volumes; inspect any state you want to keep first. Merely
  deleting namespaces or re-running `stack-up sim` can reuse persistent
  hostpath-backed volumes.

## Troubleshooting

| Symptom | Check or fix |
|---|---|
| `login browser binding missing or invalid` | Open `http://127.0.0.1:8080`, not `localhost`; keep the `just sim-tunnel` forwards running and do not mix hostnames mid-login. |
| Browser cannot resolve the issuer | Verify `getent hosts 127-0-0-1.sslip.io` returns `127.0.0.1`; add that hosts entry if the network has no wildcard DNS. |
| StarRocks FE exits with `Free capacity left for meta dir ... is less than 5GB` | Free space on the minikube storage filesystem (or lower the StarRocks metadata headroom only in the disposable manifest); the example expects at least 5 GiB free. |
| StarRocks BE loops with `fork: Resource temporarily unavailable` | Under rootless Podman the minikube container may hit a low pids limit; raise it with `podman update --pids-limit=-1 aster` and restart the StarRocks pod. |
| `authentik-sim-setup` or `sim-e2e` cannot connect | Wait for `kubectl -n authentik get pods` to show `authentik-server` Ready, and stop any existing forward on ports `8080` or `19000` (`just sim-tunnel` or another tool) before `just sim-setup` / `just sim-e2e`; both recipes require their own forwards. |
| `just stack-up sim` refuses the context | The recipes require `kubectl config current-context` to equal `ASTER_KUBE_CONTEXT` (default `aster`). Run `just use-minikube` after `just minikube-start`, or set `ASTER_KUBE_CONTEXT` to the intended local context. |

For the underlying configuration and security boundaries, see
[deployment](deploy.md), [catalogs and compute](catalogs-and-compute.md), and
the [example README](../examples/starrocks-authentik-polaris/README.md).
