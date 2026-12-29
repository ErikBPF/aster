# aster — contributing

`aster` is a git-backed SQL notebook: a Rust workspace (web + TUI + controller)
over pluggable query engines and catalogs. This file is the human contract for
working here. [Agent instructions](AGENTS.md) add local guidance for agents.

## Environment

Everything comes from the declared devenv. Do not install toolchains by hand and
do not rely on a host-wide `cargo`.

```bash
devenv shell          # cargo, clippy, rustfmt, kubectl, helm, kubeconform, devspace
just                  # lists every recipe
just check            # cargo check --workspace --all-targets
just test             # unit tests, every crate
just bdd-fixtures     # verify disposable services with Podman and Docker Compose
just bdd-map          # regenerate the journey and module index
just bdd              # run the inventory and both strict Cucumber suites
just features         # checks each *.feature has a Feature and Scenario
just bdd-tooling      # verify repository, image, chart and local recipe checks
just providers-check  # ports, providers and selection sites match the matrix
just ci               # includes chart lint and the managed deployment fixture
```

Optional `just remote-*` recipes require `ASTER_BUILD_HOST`; there is no
implicit host. They sync the workspace and run the same commands remotely
inside `devenv shell`. `just check` builds locally inside devenv.

## Facts before code

Read the source that owns the behavior and its callers. Record what happens
today, the revision, the command or source location, and what that evidence
cannot establish. For a deployment claim, check the deployed configuration and
the running system. A local fixture establishes only what it exercised.

## Where behavior contracts live

Keep each `.feature` in the same directory as the definition it describes.
Name it for the behavior. The three levels describe ownership and scope.
They do not require three directory trees.

| Level | What the contract describes | Recommended Aster example |
|---|---|---|
| Component | Why the component exists and what it delivers to its consumers. Place it beside the component definition. | `crates/engines/run-queries.feature` beside [the engine crate manifest](crates/engines/Cargo.toml) |
| Module | What callers can observe through the interface, across implementations. Place it beside the trait, public API or protocol declaration. | `crates/core/src/execute-query.feature` beside [`QueryEngine`](crates/core/src/engine.rs) |
| Implementation | Concrete mechanics, defaults and edge cases. Place it beside the code that produces them. | `crates/engines/src/trino-routing.feature` beside [`statement_headers`](crates/engines/src/lib.rs), covering the routing header when configured and its omission otherwise |

For a substantial behavior, cover all three levels. For a small change, cover
at least the module contract and every affected level. Pin each mechanic or
default at implementation level. Use separate `.feature` files for each level, even
when the definitions share a directory or source file. Keep one authoritative
copy of each rule.

For changes across owners, start with the [journey](docs/bdd.md). Reuse its
`@flow-<name>` on the related contracts. Check each rule within its owner and
verify the handoff across owners in the journey.

The engine paths above illustrate placement. For a working example, follow
[session state](crates/core/src/session-state.feature) beside
[`SessionRegistry`](crates/core/src/state.rs) to its [binding](crates/core/tests/features.rs).
The [inventory](crates/server/tests/behavior_map.rs) scans root-level contracts, `docker/`, `crates/`, `features/`,
`charts/aster/` and `terraform/access-policy/`. Declare each new contract’s
[capability and definition](docs/bdd.md#contract-placement) at feature level.
The core and server runners each search their
entire crate, including the existing `features/` directory. Other crates need
a runner before the same claim applies. Keep a contract discoverable while
moving it. Update the file, discovery, bindings and links together. Regenerate
the [index](docs/behavior-index.md) with `just bdd-map` and verify each example
runs once in its intended suite.

## The rules

1. **Start with behavior.** Add scenarios for new behavior and edit them for
   changed behavior. If code disagrees with an accepted contract, fix the code
   or explicitly revisit the decision. Bind new and changed scenarios before
   merge. Only untouched legacy drafts may remain unbound. See
   [API and tests](docs/api-and-tests.md) for runner scope.
2. **Tests live with their owner.** In-file `#[cfg(test)]` for a unit;
   `crates/<crate>/tests/` for anything exercising the public API. No shared
   test-only crate unless two crates genuinely share a harness.
3. **`core` has no IO.** No `tokio`, `reqwest`, `sqlx`, `std::fs`, or
   `std::process` in `aster-core`. Ports (traits) live in core; adapters live in
   `engines`, `catalogs`, or `server`.
4. **Blocking work goes off the async runtime.** Shelling out, filesystem, and
   CPU-bound loops use `tokio::task::spawn_blocking`.
5. **Secrets never print.** No `#[derive(Debug)]` on a type holding a token,
   password, or client secret; write the `Debug` impl and redact.
6. **Errors at the boundary.** `thiserror` in libraries, `anyhow` in binaries.
   Internal detail (git stderr, upstream bodies) is logged, never returned to a
   client above a 4xx.
7. **Public enums are `#[non_exhaustive]`** unless exhaustiveness is deliberate.
8. **Keep `main.rs` a composition root.** Routing, handlers, and identity live
   in modules (`web.rs`, `ai.rs`, `identity.rs`, …), not in the entrypoint.
9. **One way to add a plugin.** A new engine/catalog implements the core trait
   and is registered by kind; do not branch on kind anywhere else. Every domain
   that talks to an external system is listed in
   [docs/provider-matrix.md](docs/provider-matrix.md) with its trait, providers
   and selection site; `just providers-check` fails if a trait is missing from
   that table or a selection site stops refusing unknown names. Adding a
   provider means a new implementation plus one arm in the selection function —
   never a `match` at a call site.
10. **No new dependency without a reason in the PR.** Stdlib or an
    already-present crate first.
11. **An endpoint is declared once, in `proto/aster.proto`.** The generated
    service (`crates/server/src/api.rs`) is what gRPC, Connect JSON and gRPC-Web
    all use; the `/api/*` JSON handlers are legacy and only stay while the
    server-rendered page uses them. Regenerating needs `protoc`, which the
    devenv shell and both Docker images provide.

## Containers and deployment

Default delivery is container + chart, both living in this repo:

- `docker/Dockerfile.server` builds `aster-server` **and** `aster-controller`
  from one image; `docker/Dockerfile.tui` builds the terminal client.
- `docker-compose.yml` is the local stack (server, controller, PostgreSQL,
  Valkey and development Keycloak) and is the first stack a change must keep
  working.
- `charts/aster/` is the Helm chart. Render, lint and package it before every
  release:

```bash
just ci                 # includes chart-lint
just release-check      # ci + dist/aster-<version>.tgz
```

Images come from any public registry. `charts/aster/values.yaml` defaults to the
published Docker Hub image `docker.io/erikbogado/aster:v<version>`; `just chart-install`
overrides it to the `aster-server:local` image `just build-minikube` side-loads into
minikube. Pin a digest for a release.

## Release

1. Bump the workspace version in `Cargo.toml` and `version`/`appVersion` in
   `charts/aster/Chart.yaml` together.
2. Add the `CHANGELOG.md` section and `docs/releases/<version>.md` with scope,
   install, monitoring, persistence and known limitations.
3. Run `just release-check` on a clean checkout.
4. Commit, tag `v<version>`, push the tag, and attach `dist/aster-<version>.tgz` to the
   GitHub release. The release workflow publishes the multi-platform
   `docker.io/erikbogado/aster:<tag>` (`linux/amd64` and `linux/arm64` on
   native GitHub-hosted runners, using repository secrets
   `DOCKERHUB_USERNAME` and `DOCKERHUB_TOKEN`) and pushes the Helm chart to
   `oci://ghcr.io/erikbpf/charts` for Artifact Hub indexing.
5. Record the image digest in the release notes. Never reuse a tag.

## Change flow

Start with [facts and evidence limits](#facts-before-code). For behavior
changes, follow these steps with or without the agent commands.

1. **Agree on examples (`/pl`).** For each [affected level](#where-behavior-contracts-live),
   record the owner, definition path, active `.feature` path and scenario title.
   Use paths relative to the repository root. Keep open questions separate.
2. **Plan verification (`/ip`).** Map each example to a binding, command and
   expected assertion. Check discovery and name the test for each handoff.
   If a runner is missing, mark the draft and record who will bind it and how.
3. **Observe RED and GREEN.** Run the focused example and capture the expected
   assertion failure before implementing. An undefined step or broken environment
   does not count. Rerun the same example, owner suite and affected journeys.
   Call a scenario automated only with a runnable binding and observed RED and
   GREEN. Run `just bdd-map`, `just bdd` and `just ci` in `devenv shell`.
4. **Review (`/rv`).** Compare the request, examples, diff and actual results.
   Report missing RED, skipped, unbound or duplicate scenarios and untested
   boundaries.

For example, follow `@flow-compute` from the [core grant](crates/core/features/authorization.feature)
through [server authorization](crates/server/features/query-authorization.feature)
to the [compute journey](crates/server/features/journey-compute.feature).
In “Knowing an engine name does not let Bob bypass his grants”, the
[server runner](crates/server/tests/contracts.rs) must observe HTTP 403, zero
engine calls and a refused audit event. Alice's permitted query checks that
the engine is reachable. This fixture cannot establish live SQL permissions.

For every PR, verify documentation links and claims. Update the
[handbook](docs/README.md) when shipped behavior or an owner command changes.
Label planned behavior. Update the proposal in `platform` when a cross-repo
decision changes. Use the [PR template](.github/pull_request_template.md),
including from the CLI. Keep one change per PR and land dependencies first.
During human review in `tuicr`, treat `issue` comments as blocking and answer
every other comment.

Commit messages are Conventional Commits (`feat(core): ...`), imperative,
explaining why and what was verified. Never commit secrets, `.env`, or files
under `secrets/`.

## Reporting security issues

Do not open a public issue for a vulnerability. Report it privately to the
maintainer (see `platform` repo conventions) with reproduction steps and impact.
