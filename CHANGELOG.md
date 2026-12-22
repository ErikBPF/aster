# Changelog

All notable changes to Aster are recorded here. The project uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html); alpha releases may
change configuration and data formats without a migration path.

## [0.1.8] - 2026-12-22

Feature release naming the signed-in user and letting the catalog tree go deeper.

### Added

- The app header shows the signed-in user's pretty name from the configured
  `ASTER_IDP_DISPLAY_NAME_CLAIM` (default `preferred_username`) instead of the
  pairwise OIDC subject. The name is display only: the subject stays the
  authorization, ownership and grant key, and remains the header element's
  `title`. An absent, blank, over-long or control-character claim falls back to
  the subject.
- The catalog tree expands through **nested namespaces** to the tables at the
  leaf. Polaris lists children with `?parent=`, which the adapter did not ask
  for, so a child namespace was invisible; a namespace now returns its children
  and its tables together, the rail nests them, and the browser search index
  walks the tree to a documented depth. A catalog without nesting behaves as it
  did. `crates/server/features/catalog-navigation.feature` carries the new
  scenarios.

### Changed

- Helm chart version `0.1.8` defaults to the `v0.1.8` image.

### Known limitations

See [the 0.1.8 release notes](docs/releases/v0.1.8.md#known-limitations).

## [0.1.7] - 2026-12-21

Release carrying the Terraform-managed access policy and the base-path fix.

### Added

- Terraform-managed access. The server loads a reviewed, immutable JSON policy
  once at startup when `ASTER_ACCESS_POLICY_FILE` and `ASTER_ACCESS_POLICY_SHA256`
  name it and pin its digest; an unreadable file, a bad pin, an invalid grant or
  a missing protected binding blocks startup. Group rules then decide which
  catalogs, compute and AI models a signed-in user may use, and a signed-in
  administrator gets a read-only **Admin** page showing the active revision and
  its group rules, with no edit control and no credential. Omitting both
  settings selects legacy mode, so a deployment that does not mount a policy is
  unchanged. See
  [`docs/deploy.md`](docs/deploy.md#terraform-managed-access) and
  `crates/server/features/terraform-access.feature`.
- The *Admin* tab appears only for a caller the loaded policy marks as an
  administrator; the page states the revision and is read-only by construction.

### Fixed

- A deployment behind a path-preserving gateway mounts its whole surface under a
  prefix, and `nest` matches the prefix and the prefix with a path under it — but
  not the bare prefix with a trailing slash, which is the form a browser asks for
  when the URL is typed or linked with one. `/aster` answered 303 while `/aster/`
  answered 404. The bare mount now redirects to the prefix, and the route is
  registered only when a prefix is configured, so a deployment at the root is
  unchanged.
- `crates/server/features/base-path.feature` gains *"The bare mount with a
  trailing slash is answered"*, bound in `crates/server/tests/contracts.rs`.

### Changed

- Helm chart version `0.1.7` defaults to the `v0.1.7` image.

### Known limitations

- The Terraform-managed access contract is `@unautomated`: its scenarios are
  draft Gherkin bound to no runner yet, so the feature ships on review and
  targeted tests rather than on an executable end-to-end contract.
- A managed deployment cannot be returned to legacy mode by removing both
  settings; roll out a compatible revision that preserves revocations instead.

See [the 0.1.7 release notes](docs/releases/v0.1.7.md#known-limitations).

## [0.1.6] - 2026-12-18

Feature release letting a catalog hold no credential and authorize every browse
as the signed-in user.

### Added

- A catalog marked `protected` (the `ASTER_CATALOGS` seventh field `protected`,
  or `catalogs[].protected` in the chart) browses with the signed-in user's
  provider token instead of a server credential, so the catalog enforces
  per-user authorization. A protected catalog that also carries a token or
  credential refuses startup, and a browse with no unexpired session token is
  refused rather than falling back to a server credential.
- `features/protected-catalog.feature` beside the catalog and server crates with
  executable tests, and `features/protected-catalog-chart.feature` with
  `tests/protected-catalog-chart.sh` for the chart render. The new
  `*_as` catalog methods default to the existing ones, so non-Polaris adapters
  and every unprotected catalog behave exactly as before.
- Only the Polaris adapter forwards the caller token, so `protected` is refused
  at registration for every other kind rather than silently browsing without a
  session.

### Changed

- Helm chart version `0.1.6` defaults to the `v0.1.6` image.

### Known limitations

See [the 0.1.6 release notes](docs/releases/v0.1.6.md#known-limitations).

## [0.1.5] - 2026-12-18

Patch release fixing startup on a database whose schema is not `public`.

### Fixed

- The metadata migration that retires `llm_configs` resolved the table through an
  explicit `public` qualifier, so a deployment whose role keeps its tables in a
  schema of its own — and holds no right to `public`, which is how the platform's
  PostgreSQL module creates it — failed at startup with
  `permission denied for schema public`. The name resolves through the role's
  search path now, which works under either layout.
- `features/db-schema-search-path.feature` with
  `tests/db-schema-search-path-postgres.sh` reproduces the deployment shape (its
  own schema, `search_path` set to it, no right to `public`), seeds a
  registration, runs the migration and requires the registration to become the
  default helper. `just db-search-path-check` runs it.

### Changed

- Helm chart version `0.1.5` defaults to the `v0.1.5` image.

### Known limitations

See [the 0.1.5 release notes](docs/releases/v0.1.5.md#known-limitations).

## [0.1.4] - 2026-12-18

Feature release exposing the simulation switches a plain-HTTP query engine needs.

### Added

- `server.simMode` and `server.allowProtectedMetadata` set `ASTER_SIM_MODE` and
  `ASTER_ALLOW_PROTECTED_METADATA`, so a StarRocks engine on a non-HTTPS endpoint
  can keep a protected binding. The metadata policy requires simulation mode, and
  the chart refuses it at render time otherwise. Development only: neither switch
  replaces per-caller data policy.
- `features/chart-sim-mode.feature` with `tests/chart-sim-mode.sh`, run by
  `just chart-sim-mode-check` and included in `just ci`.

### Changed

- Helm chart version `0.1.4` defaults to the `v0.1.4` image.

### Known limitations

See [the 0.1.4 release notes](docs/releases/v0.1.4.md#known-limitations).

## [0.1.3] - 2026-12-17

Patch release publishing multi-architecture images from native runners.

### Changed

- Release workflow builds `linux/amd64` on `ubuntu-latest` and `linux/arm64`
  on `ubuntu-24.04-arm`, pushes each image by digest, and merges them into one
  multi-platform index for `docker.io/erikbogado/aster:v0.1.3` and `:latest`
  without QEMU emulation.
- Helm chart version `0.1.3` defaults to the `v0.1.3` image.

### Known limitations

See [the 0.1.3 release notes](docs/releases/v0.1.3.md#known-limitations).

## [0.1.1] - 2026-12-17

First non-prerelease release adding configurable base-path deployment.

### Added

- Configurable base path for the server (`ASTER_BASE_PATH`) and Helm chart
  (`server.basePath`, `ingress.path`) so a path-preserving proxy can mount
  Aster under a sub-path; routes, probes and generated links use the prefix.

### Changed

- Publish the image and Helm chart as non-prerelease `0.1.1`; the chart no
  longer sets Artifact Hub pre-release metadata.

### Known limitations

See [the 0.1.1 release notes](docs/releases/v0.1.1.md#known-limitations).

## [0.1.0-alpha.1] - 2026-12-07

First alpha release.

### Added

- Git-backed SQL notebooks with a browser workspace, terminal client, notebook
  ownership, revision history and optional team Git workspaces.
- Query engines: Trino (service token or verified provider passthrough), Spark
  Connect, and StarRocks over the FE HTTP SQL API.
- Metadata catalogs: Polaris with protected/unprotected bindings, contract
  intake and compiled catalog projection.
- OIDC login with verified-session token passthrough to protected engines, and a
  development-only identity seam for private clusters.
- Helm chart with in-chart PostgreSQL and Valkey, notebook and catalog-asset
  PVCs, optional Ingress, NetworkPolicy, ServiceMonitor, and generated or
  existing Secrets.
- Prometheus metrics on a separate listener, OTLP trace export, request and
  query audit.
- Independent Authentik simulation covering Aster -> StarRocks -> Polaris.
- Release workflow publishing the Docker Hub image and the OCI Helm chart for
  Artifact Hub, with Artifact Hub chart metadata.

### Known limitations

See [the alpha release notes](docs/releases/v0.1.0-alpha.1.md#known-limitations).
The notable ones: one server replica, server-only monitoring, development
identity by default, and `helm uninstall` deleting chart-created PVCs.
