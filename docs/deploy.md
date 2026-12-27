# Run and deploy Aster

Enter `devenv shell` in the repository root. Nix provides Rust, `just`,
Podman/Kubernetes tooling and `protoc`; [the justfile](../justfile) owns the
commands. Aster is a standalone application and the default stacks use mock
or public upstream services. Do not point the development identity seam at a
public endpoint.

| Path | Commands | What it proves |
|---|---|---|
| Bare server | `ASTER_BIND=127.0.0.1:8080 ASTER_ENGINES='mock-local;mock;local' ASTER_CATALOGS='mock-local;mock;local' ASTER_CATALOG_BINDINGS='mock-local;mock-local;mock-local;unprotected' just run` | Browser/API against in-process metadata and mock providers. Open `http://127.0.0.1:8080/dev-login`. No durable database or live query engine. |
| Compose | `just compose-up`; `just compose-logs`; `just compose-down` | Server, controller, PostgreSQL, Valkey and development Keycloak with mock catalog/engine. Compose creates named volumes for notebooks, database and state. |
| Full local stack | `just stack-bootstrap local`; `just stack-status` | Dedicated minikube with Aster, Polaris/RustFS, Trino/Gateway, Spark Connect and a single-node StarRocks. Resource defaults are 12 CPUs and 64 GiB; override `ASTER_STACK_CPUS` and `ASTER_STACK_MEMORY` for a smaller host. |
| Helm chart | `just chart-lint`; `just minikube-start`; `just build-minikube`; `just chart-install` | Standalone chart with its own PostgreSQL, Valkey and development login, published as an OCI chart for Artifact Hub and defaulting to the Docker Hub image; `just chart-install` overrides the image to the locally side-loaded tag for minikube. Set reachable engine/catalog endpoints in chart values. [Chart README](../charts/aster/README.md) owns the supported values, monitoring and persistence contract, and OIDC setup; [release notes](releases/v0.1.8.md) list known limitations. |

The DevSpace stack and standalone Helm chart are alternative installations in
the same local namespace. Choose one on a cluster. `just stack-down local`
purges the DevSpace profile; `just chart-uninstall` removes the Helm release.
Chart install/uninstall and stack deploy/teardown require the current Kubernetes
context to match `ASTER_KUBE_CONTEXT` (default `aster`); an empty context is
refused. They pass that checked context explicitly to Helm or DevSpace, so a
later ambient context switch does not redirect the command. Bootstrap and status
also pass their selected context explicitly. `just chart-uninstall` succeeds
when the release is already absent and reports other Helm failures.
`just local-stack-context-check` checks these recipe boundaries with fake clients;
it does not start a cluster or establish native-client runtime behavior.
`just getting-started-check` checks the `just getting-started` phase order and
failure propagation with stubbed phases.
Inspect state before removing volumes or deleting the minikube profile.
For the DevSpace stack, `kubectl -n aster port-forward svc/aster-server 8080:80`
exposes the UI on the workstation's loopback interface. Compose binds its API,
metrics, database, Valkey and Keycloak ports to loopback by default; set
`ASTER_PORT` and the other `ASTER_*_PORT` values only when another binding is
deliberately needed.

### Native benchmark notebook demo

The isolated Authentik demo has a checked-in overlay under `k8s/benchmark/`.
It updates an **existing** demo release and preserves its Secret references,
PostgreSQL ownership metadata, notebook PVC and identity proxy. It does not
provision Authentik users or replace the standard stack-bootstrap workflow.

Inside the declared devenv, with `KUBECONFIG` set to the isolated target and
`ASTER_KUBE_CONTEXT=aster-demo` (mutation recipes reject other contexts):

- `just benchmark-backend-up`: validate and deploy the native synthetic-only
  Trino `tpch`/`tpcds` backend.
- `just benchmark-bundle-check`: check every captured table/column against its
  separate pinned ODCS artifact, then validate the bundle through runtime intake.
- `just trino-catalog-check` and `just benchmark-ui-check`: focused protocol/UI
  checks; the UI check uses fixture HTTP responses, not live Trino.
- `ASTER_BENCHMARK_TRINO=http://localhost:18090 just trino-benchmark-live`: with
  a scoped Trino forward, verify actual adapter metadata for every tiny table.
- After CI, chart/Compose checks and `just build-minikube`, set
  `ASTER_DEMO_REGISTRATION` to the existing external registration record and run
  `just benchmark-deploy sha256:<loaded-image-digest>`. This preserves identity
  secrets by reference; never put credential values in the registration argument
  or chart values. Keep the prior image and Helm revision for rollback.
- On Build-host, set `ASTER_DEMO_EVIDENCE` and run `just benchmark-demo-e2e`. It opens
  scoped loopback forwards, reads demo login credentials directly into memory,
  exercises real login/notebooks/catalogs, temporarily revokes then restores
  Alice's exact group list, and writes non-secret receipts. Run again after a
  server restart with `ASTER_DEMO_NOTEBOOK=<receipt notebook>` to prove persistence.

The bundle covers 8 TPC-H and 25 TPC-DS tables (including `dbgen_version`). It is
synthetic descriptive material, not business SLAs or measured quality. Browser
catalog/schema selection routes SQL and persists with the cell; it is not SQL
target authorization. Keep this backend isolated from real data.

## Configuration boundaries

| Setting | Meaning |
|---|---|
| `ASTER_BIND`, `ASTER_METRICS_BIND` | API listener (default `0.0.0.0:8080`) and separate metrics listener (default `0.0.0.0:9090`). Bind to loopback when using dev login on a remote host. |
| `ASTER_BASE_PATH` | Gateway sub-path where the app is mounted, for example `/aster`. Empty (default) serves at the root. A path-preserving proxy forwards the prefix unchanged, so Aster mounts every route and emits every link under the prefix. Normalized to one leading slash and no trailing slash; a malformed value refuses startup. |
| `ASTER_SIM_MODE`, `ASTER_ALLOW_PROTECTED_METADATA` | Simulation switches for a disposable cluster, exposed as `server.simMode` / `server.allowProtectedMetadata` (both off). `simMode` lets a StarRocks engine on a plain-HTTP endpoint keep a protected binding, which the config guard otherwise refuses; `allowProtectedMetadata` exposes catalog and engine names to a signed-in reader and the server refuses it unless `simMode` is set too. Development only: neither replaces per-caller data policy. |
| `DATABASE_URL`, `ASTER_METADATA_STORE` | PostgreSQL metadata or process memory. PostgreSQL holds grants, audit, personal helpers and default chat history. |
| `ASTER_STATE_URL`, `ASTER_STATE_STORE` | Valkey or process memory for sessions, handshakes and working state. |
| `ASTER_CONVERSATION_DATABASE_URL`, `ASTER_CONVERSATION_STORE` | Optional independent PostgreSQL for private notebook chat; `metadata` is default, `postgres` selected when a dedicated URL is supplied, `memory` is disposable. |
| `ASTER_NOTEBOOK_DIR`, `ASTER_NOTEBOOK_BRANCH` | Git-backed notebook checkout and one configured local branch. |
| `ASTER_NOTEBOOK_MODE` | Explicit `local` mode keeps owner-checked local notebooks usable alongside contract-team policy. Team/GitHub workspace activation remains separate; existing default restrictions are retained. |
| `ASTER_ENGINES`, `ASTER_CATALOGS`, `ASTER_DEFAULT_ENGINE`, `ASTER_DEFAULT_CATALOG` | Engine/catalog inventory and defaults; syntax and current capabilities are in [catalogs and compute](catalogs-and-compute.md). A catalog entry's optional seventh field `protected` browses it with the signed-in user's token and no server credential, so the catalog enforces per-user authorization; a protected catalog that also carries a `token` or `credential` refuses startup, and a browse with no unexpired session token is refused. |
| `ASTER_CATALOG_BINDINGS` | Comma-separated `browse_catalog_id;engine_id;native_sql_catalog;unprotected|protected` bindings. The policy field is required. `unprotected` is for isolated development fixtures. A protected Trino query needs the explicit token/CA configuration or `passthrough` mode and enforcing backend policy described in [catalogs and compute](catalogs-and-compute.md); a protected StarRocks binding uses the session's provider token but its per-user authorization needs Ranger. Protected metadata and Spark remain closed by default; the simulation's explicit `ASTER_ALLOW_PROTECTED_METADATA=1` plus `ASTER_SIM_MODE=1` is the only metadata exception. The binding alone does not establish per-user data policy. |
| `ASTER_GRANTS` | Development seed in `subject:engine` form; not a substitute for backend per-user data policy. |
| `ASTER_CONTRACTS_DIR` | Contract files loaded at startup. |
| `ASTER_CATALOG_ASSETS_DIR` | Optional existing Git checkout for catalog Markdown and images. Empty disables the catalog Docs tab; the path must be persistent and writable by the server user. |
| `ASTER_IDP_KIND`, `ASTER_OIDC_*`, `ASTER_IDP_*`, `ASTER_DEV_LOGIN` | `none` selects development identity; `oidc` requires an issuer and client settings. With OIDC, do not enable the development seam on a public listener. |
| `ASTER_SHARED_MODEL_AUTHORITY_ENABLED`, `ASTER_SHARED_MODEL_USE_ENABLED`, `ASTER_AUTHENTIK_*` | Optional fresh Authentik authority for SSO shared-model administrators; ordinary shared use is a separate opt-in and remains off by default. The read token comes from a dedicated Secret, not chart values. Live revocation proof is required before enabling ordinary use. |
| `ASTER_TEAM_POLICY_FILE` | Server-owned JSON mapping team IDs to `member_claim`, `maintainer_claim` (distinct stable Authentik group UUIDs), and `allowed_repositories`. Enables the existing team registry and fresh Authentik identity without GitHub credentials or shared models. Requires OIDC, signed user UUID, HTTPS `ASTER_AUTHENTIK_API_ORIGIN` and Secret-backed `ASTER_AUTHENTIK_READ_TOKEN`; optional `ASTER_AUTHENTIK_CA_FILE` adds the isolated issuer CA. Mutually exclusive with `ASTER_TEAM_GIT_ENABLED`. Notebook targets remain inactive until verified; registration alone grants no Git access. |
| `OTEL_EXPORTER_OTLP_ENDPOINT` | Optional trace export; without it, tracing remains on stdout. |

The chart takes secret data from its generated or named Kubernetes Secret; its
[values guide](../charts/aster/README.md) describes the external database path.
The disposable stack manifests include development credentials and are not
production secret templates. Do not put helper keys, database passwords or
OAuth credentials in a values file, committed manifest or support receipt.
Build-host is one named development host using the local minikube stack, not a
runtime dependency or a deployment target for every contributor.

## Terraform-managed access

Mount a reviewed, immutable JSON file and set `ASTER_ACCESS_POLICY_FILE` and
`ASTER_ACCESS_POLICY_SHA256` to its path and lowercase SHA-256 digest. The
server loads it once at startup. An unreadable file, bad pin, invalid grant
or missing protected binding blocks startup. Omitting both settings selects
legacy mode. Never remove both settings to recover a managed deployment.
Roll out a compatible revision that preserves revocations and drain older
replicas before considering a policy change effective.

Check the JSON shape offline with `aster-server --check-access-policy policy.json`.
Startup also checks the configured inventory. For example, this policy grants
one group sales access and chat, and a separate group read-only inspection.

```json
{
  "version": 1,
  "revision": "r7",
  "groups": {
    "00000000-0000-4000-8000-000000000001": {
      "profile": "user",
      "catalogs": ["sales"],
      "compute": [{"catalog": "sales", "engine": "east"}],
      "ai": [{"model": "summary", "action": "chat"}]
    },
    "00000000-0000-4000-8000-000000000002": {
      "profile": "admin", "catalogs": [], "compute": [], "ai": []
    }
  },
  "models": {
    "summary": {
      "model": "summary-v1",
      "base_url": "https://ai.example.invalid/v1",
      "token_env": "ASTER_AI_TOKEN_SUMMARY"
    }
  }
}
```

Use OIDC with `ASTER_IDP_USER_UUID_CLAIM`, `ASTER_AUTHENTIK_API_ORIGIN` and a
secret-backed `ASTER_AUTHENTIK_READ_TOKEN`. Leave `ASTER_DEV_LOGIN` unset.
Set `ASTER_AUTHENTIK_EDITOR_GROUP_UUID` to preserve notebook editing for current
members. Without it notebook writes are denied. The Admin tab shows the active
revision and group rules. Admin alone grants no compute, data or AI rights.

Grant complete catalog and engine pairs. Configure protected Trino with
verified delegation or passthrough and enforce access on the backend, including
qualified SQL against other catalogs. Verify that policy separately before rollout.
A catalog grant permits discovery through Aster's metadata credentials, subject
to existing contract and team restrictions.

Both shared and personal helpers require an approved model and destination.
The `chat` and `generate_sql` actions authorize distinct application operations.
Resolve each `ASTER_AI_TOKEN_*` key through the server secret provider. Retain
the personal keyring for encrypted user registrations. Managed mode ignores
`ASTER_GRANTS`, disables MCP and rejects legacy shared-model registry flags.
Sessions, notebook ownership, audit, preferences and conversations still use
their configured stores.

### Generate and install a policy

The [Terraform module](../terraform/access-policy/main.tf) takes the `revision`,
`groups` and `models` fields shown above. It adds version 1 and hashes the
exact JSON string. A release root can use the following module call and
pass the output as a values layer to its existing Helm release. Use a
pinned Aster source revision and the matching published chart. The local
path below assumes a release root at the Aster source root.

```hcl
# access.json is the example above, with real group UUIDs and destinations.
locals {
  reviewed = jsondecode(file("${path.module}/access.json"))
}

module "access" {
  source = "./terraform/access-policy"
  policy = {
    revision = local.reviewed.revision
    groups   = local.reviewed.groups
    models   = local.reviewed.models
  }
}

# In helm_release, keep the policy layer last.
# values = [file("release.yaml"), jsonencode(module.access.helm_values)]
```

Merge with the following release settings. Supply endpoints and existing
Secret names appropriate for the installation. Keep actual credentials
out of Terraform, Helm values and the policy. Treat the policy and Helm
release history as restricted operational configuration.

```yaml
server:
  identity:
    kind: oidc
    issuer: https://id.example.invalid/application/o/aster/
    clientId: aster
    clientSecretSecretName: aster-oidc
    redirectUri: https://aster.example.invalid/callback
    userUuidClaim: aster_user_uuid
  managedAccess:
    authentikApiOrigin: https://id.example.invalid
    editorGroupUuid: 00000000-0000-4000-8000-000000000003
    secretName: aster-managed
  catalogBindings: sales;east;sales;protected
engines:
  - id: east
    kind: trino
    endpoint: https://east.example.invalid
    passthroughCaConfigMap: east-trust
catalogs:
  - id: sales
    kind: polaris
    endpoint: https://catalog.example.invalid
    catalog: sales
    protected: true
```

The OIDC Secret needs `oidc_client_secret`. The managed Secret needs
`ASTER_AUTHENTIK_READ_TOKEN` and each model's named token key. To keep
encrypted personal registrations available, set
`server.managedAccess.personalModelActiveKey` to the active key ID and
include `ASTER_PERSONAL_MODEL_KEYS` in that Secret. Keep the prior decryption
keys. The `east-trust` ConfigMap supplies `ca.crt`. Grant passthrough only
to trusted HTTPS Trino endpoints configured to accept the user's access
token and enforce SQL policy. Verify both a permitted read and a denied
fully qualified read at the engine.

The chart uses a read-only immutable ConfigMap per digest. Changing the
digest replaces the single server pod, so plan for a brief interruption.
Keep the generated `policyJson` and `sha256` together. Do not reserialize
the JSON or append a newline. A missing or stale pin fails rendering.
Omitting the entire `server.managedAccess` section selects legacy mode.
Roll forward with a compatible policy preserving revocations if recovery
is needed. Confirm the active revision in Admin.

Run `just chart-lint managed-deployment-validation` in the project shell.
The check uses OpenTofu locally and Terraform in hosted CI. It plans
without providers, renders Helm and starts the local server against
fixture settings. No Kubernetes, Authentik or Trino instance is contacted.

## Identity and terminal client

**Authentik is the ODCS catalog demo identity platform.** The older Compose
Keycloak fixture only exercises generic OIDC login; it cannot supply Aster's
fresh Authentik membership checks. The isolated Build-host deployment and its
first-test evidence are recorded in [the current receipt](plans/odcs-ai-catalog-rv.md).

Without `ASTER_OIDC_ISSUER`, Aster accepts the development header/cookie
identity seam. The Compose Keycloak realm in
[`keycloak/aster-realm.json`](../keycloak/aster-realm.json) is a local OIDC
evaluation fixture. To use it, point the host-run server at the realm issuer,
set the client ID, client secret and redirect URI through the environment, and
leave `ASTER_DEV_LOGIN` unset. For this Keycloak realm set
`ASTER_IDP_SCOPES=profile`. Its client mapper supplies the groups claim and
the realm rejects the default `groups` scope. Authentik uses the same `oidc` provider with
its own issuer and client settings. `ASTER_OIDC_ADMIN_GROUP` and
`ASTER_OIDC_EDITOR_GROUP` map verified group claims to app roles; this does not
yet create per-user engine or catalog data identities.
`ASTER_IDP_USER_UUID_CLAIM` optionally names a signed top-level ID-token claim
carrying a stable UUID. An absent or malformed claim leaves the session without
that UUID. The claim alone does not enable shared-model access or fresh group
revocation: the independent HTTPS API reader and registered team mapping are
also required.
`ASTER_IDP_DISPLAY_NAME_CLAIM` names the signed claim whose value the app header
shows as a pretty name; it defaults to `preferred_username`. The value is
display only: it never reaches an authorization, ownership, grant or audit
decision, and the pairwise `sub` stays the key for all of them. An absent,
blank, control-character or over-long claim falls back to showing the subject.

OIDC login is browser-bound: `/login` places its unpredictable per-attempt state
in a host-only, HttpOnly, SameSite=Lax cookie lasting five minutes. `/callback`
requires exactly one matching cookie **before** consuming the shared handshake.
Missing, mismatched or duplicate bindings neither consume the attempt nor clear
another pending login. Matching success, provider refusal, exchange failure or
expired handshake clears the binding; the shared store still enforces its own
expiry and atomic single use. PKCE and ID-token nonce validation are unchanged.
Cookie Secure handling uses the configured `ASTER_OIDC_REDIRECT_URI`, never
Host/Forwarded headers. HTTPS (and unknown callback configuration) uses a
`__Host-` binding cookie with Path=/, Secure and no Domain. Explicit HTTP demo
callbacks use the non-prefixed cookie without Secure. Session creation/deletion
uses the same configured Secure policy.

Demo passwords remain in Secret `aster-authentik-demo-login`, namespace `aster`,
on the isolated `aster-demo` context. Consumed local `*.secrets.json`
handoffs must be deleted. Use an authorized Kubernetes secret viewer through
Build-host for interactive credential access; do not dump or copy values into chat,
logs or a new handoff file.

The TUI uses the older JSON API and sends development identity headers from
`ASTER_SUBJECT` and `ASTER_ROLES` (`alice` and `editor` by default). With the
server running in development mode, `cargo run -p aster-tui` connects to
`ASTER_SERVER` (default `http://127.0.0.1:8080`). It is not an OIDC login
client; those headers must not be enabled on a public deployment.

## Compute validation gates

- `just starrocks-live-validation` starts one disposable StarRocks all-in-one
  container on a loopback port, waits for the HTTP SQL API, and runs the ignored
  `starrocks_http_sql_returns_rows` adapter test. It prints
  `starrocks-live-validation OK`.
- `just authentik-passthrough-validation` starts a disposable Authentik and a
  TLS Trino with JWT authentication, obtains a real Authentik access token, and
  runs the ignored `authentik_access_token_reaches_trino_policy` adapter test.
  It prints `authentik-passthrough-validation OK`. This validates the transport
  and Trino policy, not a production token-exchange design.
- `tests/live-backends.sh` now includes a StarRocks port-forward and a scalar
  query through the local server; it still requires the full minikube stack.


## Identity simulation on the dev stack

The `sim` profile deploys the checked-in example under
[`examples/starrocks-authentik-polaris/`](../examples/starrocks-authentik-polaris/README.md):
Authentik -> Aster -> StarRocks -> Polaris/RustFS. Follow
[getting started](getting-started.md); after `direnv allow`, the single
command is `just getting-started`.

The example is a disposable development stack with inline credentials, an
in-memory Polaris metastore and static RustFS keys; do not reuse it. The sim
sets `ASTER_ALLOW_PROTECTED_METADATA=1` together with `ASTER_SIM_MODE=1`: a
dev-only metadata policy that exposes catalog and engine names to a signed-in
reader. The server refuses the metadata flag without `ASTER_SIM_MODE=1`.
Execution still uses `execute_as_verified` and the Authentik token; the flag
does not make the binding unprotected.

All hosts resolve `127-0-0-1.sslip.io` to loopback for the browser, while the
pods use a `hostAliases` entry to the Authentik Service. That keeps one issuer
URL for the browser, Aster, StarRocks and Polaris. The StarRocks Iceberg catalog
is created with the internal root OAuth2 credential and then switched to
`iceberg.catalog.security=jwt`, so the per-query REST calls carry Alice's
Authentik token. Storage uses the static RustFS dev keys; Polaris vended
credentials are left disabled.
