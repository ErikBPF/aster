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

### Podman process budget

A fresh simulation node uses [containers.conf](../examples/starrocks-authentik-polaris/containers.conf)
during creation only. An explicit `CONTAINERS_CONF_OVERRIDE` takes precedence.
With the default Podman limit of 2,048 tasks, node systemd can cap each pod
scope at 307 tasks. The combined StarRocks frontend and backend need over 1,000.

If an existing disposable profile logs `fork: Resource temporarily unavailable`,
check `podman exec aster systemctl show -p DefaultTasksMax`. For a low limit,
prefer a fresh profile. To preserve the example's existing data, run these
commands only for a confirmed, dedicated simulation node. Replace both
occurrences of the profile and the Kubernetes context with your own.

```sh
podman update --pids-limit 16384 aster
podman exec aster systemctl daemon-reexec
kubectl --context aster -n starrocks rollout restart deployment/starrocks
```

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
   real Authentik browser login, checks StarRocks queries, downloads and MCP discovery, then exits.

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
the native `devspace deploy` directly, run `just minikube-start sim && just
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
| [Trino + TPC-H seed](../examples/starrocks-authentik-polaris/k8s/tpch.yaml) | `trino` / `polaris` | Seed writer only; creates eight TPC-H tables and the derived `orders_by_status` table in `polaris.sales` |
| [Catalog init](../examples/starrocks-authentik-polaris/k8s/catalog-init.yaml) | `starrocks` | Creates the StarRocks JWT integration and external `polaris` catalog, then switches it to JWT |

The example is development-only: it contains inline credentials, an in-memory
Polaris metastore and static RustFS keys for seeding. StarRocks uses the
caller's JWT and requests temporary storage credentials from Polaris.
Public catalog USAGE lets users select the catalog. The Aster grant controls
compute access. Recreate disposable clusters that still have the old catalog
with static storage keys. The initializer refuses readiness for that configuration.
Run `just e2e starrocks` for separate reader and browser identities.

## Manual walkthrough

The steps below are what `just getting-started` runs. Use them when you want to
inspect each phase or operate the native DevSpace project directly.

### Step 1: Start the cluster and deploy with DevSpace

```sh
direnv allow
just minikube-start sim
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
in to Authentik as Alice and counts orders with status F, O or P through
StarRocks. This checks access to the order data before the five-second
preview. An unfiltered count can use Iceberg metadata alone. The status
count must return `[[15000]]`.

### Explore orders in a notebook

The browser gate also drives this walkthrough. To repeat it yourself, run
`just sim-tunnel`, sign in and open **Catalog → polaris → sales → orders**.

1. Choose **Preview** and then **Load sample**. The simulation browses Polaris
   with its catalog credential. StarRocks reads up to 50 rows using Alice's
   delegated identity. The partial label means more rows exist. The sample
   stays out of chat. Other simulation tables have no preview grant.
   Choose **Lineage** to see how `orderstatus` feeds `sales.orders_by_status`.
   This mapping is declared alongside the seeding query. It describes a
   snapshot taken during setup, without automatic refresh or query history.
2. Choose **Ask about this table**, enter a new notebook ID and create it.
   Review the question and the bounded SQL draft. Neither runs automatically.
   Close the assistant. The example does not require a model.
3. Replace the first cell with the following query and choose **Run**.

   ```sql
   SELECT orderstatus, COUNT(*) AS orders
   FROM `polaris`.`sales`.`orders`
   GROUP BY orderstatus
   ORDER BY orderstatus
   ```

4. Expect three rows (F, O and P) totaling 15,000 orders. Download the visible
   CSV and all returned rows as JSON. Select a bar chart with **orderstatus**
   on X and **orders** on Y. Download PNG. Name the view **Orders by status**,
   pin it and save the notebook. Pinning stores display choices. Rerun the
   cell for fresh data.

The gate leaves a uniquely named `orders-*` notebook in the simulation's
ephemeral storage. It uses Alice's browser session in a local [MCP
process](ai.md#local-mcp-server) to check discovery, table metadata and the
saved notebook summary. Separate one-use MCP processes reformat the example
cell, verify the chart metadata, and run that saved revision. The gate
compares its three totals with the seeded aggregate. Look for
`StarRocks preview OK`, `Polaris lineage OK`, `Orders by status OK`,
`MCP discovery OK`, `MCP edit and saved query OK`, `Derived order totals OK`
and `aster-sim-login OK`.
The final screenshot is at `/tmp/aster-sim-ui.png` on the test host.

### Optional local inference

After `just getting-started`, run `just sim-ai` on the same host to check
StarRocks SQL drafting with a real CPU model. It downloads Ollama, Python
and `qwen2.5-coder:0.5b` (about 400 MB of weights) and starts a separate
development Aster with a mock catalog. Only a synthetic request and dialect
guidance go to the model. No ports are published and no SSO credentials,
sample rows or saved notebooks are used. The check expects a count query
for `polaris.sales.orders` and prints `Local AI draft OK` without executing
the generated SQL. Model output can vary.

The recipe removes its temporary containers and model storage. Container
images remain cached. For a permanent model in the SSO notebook, use the
[model registration and access controls](ai.md).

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
| `just stack-up sim` refuses the context | The recipes require `kubectl config current-context` to equal `ASTER_KUBE_CONTEXT` (default `aster`). Run `just use-minikube` after `just minikube-start sim`, or set `ASTER_KUBE_CONTEXT` to the intended local context. |

For the underlying configuration and security boundaries, see
[deployment](deploy.md), [catalogs and compute](catalogs-and-compute.md), and
the [example README](../examples/starrocks-authentik-polaris/README.md).
