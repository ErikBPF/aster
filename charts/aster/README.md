# aster chart

Deploys the Aster server (API + web UI) and the metadata reconcile controller.
The chart is self-contained for a private cluster: a default install renders its
own PostgreSQL and Secret, pulls the Valkey subchart, and uses public upstream
images. Read [known limitations](#known-limitations) before installing.

Release `0.1.5` targets Kubernetes 1.27 or newer.

## Install and open

The published chart defaults to the Docker Hub image
`docker.io/erikbogado/aster:v0.1.5` (`linux/amd64` and `linux/arm64`) and is
available from the OCI chart repository used by Artifact Hub:

```sh
helm upgrade --install aster oci://ghcr.io/erikbpf/charts/aster \
  --version 0.1.5 --namespace aster --create-namespace
kubectl -n aster port-forward --address 127.0.0.1 svc/aster-server 8080:80
```

For local development, `just build-minikube` builds `aster-server:local` and
side-loads it into the cluster's containerd; `just chart-install` installs the
local chart with an explicit image override, so a local install needs no
registry:

```sh
just minikube-start
just build-minikube
just chart-install                  # helm install into the aster namespace
kubectl -n aster port-forward --address 127.0.0.1 svc/aster-server 8080:80
```

Open `http://127.0.0.1:8080/dev-login`. The default identity is the
development seam; use it only on a private cluster. A rebuilt
`aster-server:local` does not change the pod template, so restart the Deployment
after a rebuild:

```sh
kubectl -n aster rollout restart deployment/aster-server
```

For OIDC, set `server.identity.kind: oidc`, the issuer, client ID, redirect URI,
and a client-secret Secret (below). Enabling Ingress requires OIDC and a
non-localhost callback. When `server.basePath` is set, include the prefix in the
redirect URI.

## Monitoring

The server exposes Prometheus metrics on port 9090 at `/metrics`. The chart
renders the `metrics` container port and Service port. Off by default because it
needs the Prometheus Operator CRDs:

```sh
--set metrics.serviceMonitor.enabled=true \
--set metrics.serviceMonitor.labels.release=kube-prometheus-stack
```

`GET /healthz` is shallow liveness. `GET /readyz` checks the metadata store and
the session store and returns 503 when either is unavailable. The chart uses
`/readyz` for readiness.

The controller and the bundled PostgreSQL/Valkey have no metrics or ServiceMonitor
in this release. Watch their pod state and logs. Enabling `networkPolicy` without
`networkPolicy.metricsNamespaces` fails at render time because Prometheus could
not scrape the metrics port.

## Persistence

Four stores are persistent by default:

| Store | Claim / source | Default | What is lost if it is removed |
|---|---|---|---|
| Notebook Git checkout | `<release>-notebooks` | 2Gi, `ReadWriteOnce` | Notebooks and their Git history |
| Metadata PostgreSQL | `<release>-postgres` | 1Gi | Grants, audit, notebook ownership, chat history |
| Catalog assets | `<release>-catalog-assets` | 1Gi | Catalog Markdown and images |
| Session state | `<release>-valkey` (subchart) | 1Gi | Sessions, OIDC handshakes, working position, passthrough tokens |

`persistence.enabled` controls the **notebook** claim only. PostgreSQL,
catalog assets and Valkey have independent switches. Empty
`storageClassName` selects the cluster default. The notebook claim is
`ReadWriteOnce` and the server is the only replica.

`helm uninstall`, `just chart-uninstall`, or disabling a store's persistence
deletes that claim. The generated Secret is also removed. Back up PostgreSQL
with `pg_dump` and copy the notebook checkout before uninstalling. The chart has
no keep-on-uninstall policy and no automatic adoption of retained claims.

## Values

Defaults render a private development installation. Engine and catalog
endpoints are placeholders until you supply reachable services.

| Value | Default and why |
|---|---|
| `image.repository` / `tag` / `digest` | `docker.io/erikbogado/aster` / `v0.1.5` / `""` (published multi-platform image; `just chart-install` overrides to `aster-server:local`). `digest` wins over the tag when set |
| `imagePullSecrets` | `[]`; applied to the server and controller only |
| `postgres.enabled` | `true`. Set `false` only with `database.host` and `secrets.existingSecret` |
| `postgres.persistence.*` | `enabled: true`, `1Gi`, cluster default class |
| `database.host` | `""`, meaning the in-chart Postgres. Cannot be combined with `postgres.enabled: true` |
| `database.sslMode` | `disable`; one of `disable`, `require`, `verify-ca`, `verify-full` |
| `secrets.existingSecret` | `""`, meaning the chart renders its own Secret. An existing Secret carries `database_url`, `state_url`, `oidc_client_secret`, and `postgres_password` when the in-chart Postgres is enabled |
| `persistence.enabled` / `size` / `accessModes` | `true` / `2Gi` / `[ReadWriteOnce]` for the notebook claim |
| `persistence.storageClassName` | `""`, i.e. the cluster default. Set it only if the cluster has no default class |
| `catalogAssets.enabled` / `size` | `true` / `1Gi`; the catalog-assets PVC |
| `valkey.enabled` / `auth.enabled` | `true` / `false`. Valkey holds session tokens; a shared deployment enables auth and supplies a matching `state_url` through `secrets.existingSecret`. The chart cannot compose the subchart password into that URL |
| `valkey.dataStorage.*` | `enabled: true`, `1Gi`, cluster default class |
| `server.replicas` | `1`. A higher value fails at render time: the notebook checkout uses an exclusive lock and an RWO claim |
| `server.basePath` / `ingress.path` | `""` / `/`. Set both to the same prefix when a path-preserving proxy mounts Aster under a sub-path; generated links and probes include the prefix. Leave `server.basePath` empty to serve at the root |
| `server.identity.kind` | `none` for a private development cluster. Use `oidc` for a shared deployment; `oidc` requires an issuer and a client-secret source |
| `server.identity.clientSecretSecretName` | `""`; existing Secret with key `oidc_client_secret`. Required with `oidc` unless `secrets.existingSecret` is set |
| `server.identity.scopes` | `openid`. Add the IdP scopes that emit the configured `groupsClaim`; Authentik needs `groups`, Keycloak can map it without the scope |
| `server.identity.redirectUri` | `http://localhost:8080/callback`. Ingress requires the real HTTPS URL; include the `server.basePath` prefix when set |
| `ingress.enabled` / `host` / `tls` / `annotations` | `false` / `aster.local` / `[]` / `{}`. Enabling it requires OIDC and a non-localhost callback |
| `metrics.serviceMonitor.enabled` | `false`; needs the Prometheus Operator CRDs. Set `labels` to whatever your Prometheus selects on |
| `networkPolicy.enabled` | `false`. When enabled, list `ingressNamespaces` and `metricsNamespaces`; the policy selects **server pods only** |
| `engines` / `catalogs` | Non-empty pools; ordering defines the default entry. Replace the sample endpoints before querying or browsing |
| `server.catalogBindings` | Comma-separated `browse_catalog_id;engine_id;native_sql_catalog;unprotected|protected`. The policy field is required. The default protected Polaris/Trino binding, so queries and metadata refuse until backend delegation is configured; use `unprotected` only for an isolated development fixture |
| `server.sharedModels.*` | Disabled by default. See the existing Secret contract in the row above; shared-model keys and the Authentik read token use separate Secrets. Do not enable ordinary use before live group-removal proof |
| `controller.enabled` | `true`; one replica, `Recreate`, applies idempotent metadata scripts |
| `podSecurityContext`, `securityContext` | Non-root 65532, read-only root filesystem, dropped capabilities, RuntimeDefault seccomp. PostgreSQL uses the upstream image defaults |

Engine and catalog pools are lists; ordering defines the default entry.

## Validation

```bash
just chart-lint        # helm lint + dependency build + scenario renders + kubeconform
just chart-package     # dist/aster-0.1.5.tgz
```

`just chart-lint` renders defaults, OIDC+Ingress, a multi-segment base path,
workspaces, ServiceMonitor, NetworkPolicy, persistence off, external database,
and existing Secret, and asserts the unsupported combinations fail.

## Release publishing

Pushing a `v<version>` tag runs `.github/workflows/release.yml`. The workflow
requires repository secrets `DOCKERHUB_USERNAME` and `DOCKERHUB_TOKEN`, publishes
the multi-platform `docker.io/erikbogado/aster:<tag>` and `:latest` for
`linux/amd64` and `linux/arm64` from native GitHub-hosted runners, packages the
chart and pushes it to `oci://ghcr.io/erikbpf/charts`. Register that OCI repository once in
Artifact Hub to list it; the chart annotations supply its metadata. After the
first publication, add `artifacthub-repo.yml` with the repository ID and push
it as the OCI `artifacthub.io` artifact to claim ownership. The chart `version`
and `appVersion` must match the tag without the leading `v`.

## Known limitations

- One server replica and one notebook writer.
- Session and OIDC cookies stay scoped to `Path=/` on the host when
  `server.basePath` is set; use a dedicated host if other applications share it.
- Monitoring covers the server only.
- Development identity accepts caller-supplied subject/role headers.
- Valkey is unauthenticated by default; it carries session tokens.
- `helm uninstall` and `persistence.enabled=false` delete data, and no claim is
  retained.
- Generated Secrets only survive in-cluster `helm upgrade`; GitOps renderers
  must set `secrets.existingSecret`.
- The NetworkPolicy selects server pods only; PostgreSQL and Valkey keep their
  upstream defaults.
- PostgreSQL runs the upstream entrypoint and is not hardened for a
  `restricted` Pod Security namespace. Its data lives at the claim root by
  default; set `postgres.persistence.subPath` for a CSI volume with
  `lost+found`, and move existing data into that subdirectory before upgrading.
- Images and charts are unsigned; the Docker Hub image is built for
  `linux/amd64` and `linux/arm64`. Pin the image digest and verify provenance
  for shared deployments.
