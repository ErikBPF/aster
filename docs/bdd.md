# Aster from a user journey to a test

An editor can discover a table, save a query in Git, ask a helper for context and run the query on permitted compute. Each action crosses a different boundary. Start with the user outcome below, then follow the linked [feature index](behavior-index.md) to the rules that make it true.

Run `just bdd-explore` in the project shell to build `dist/aster-behavior.html`. Open it locally to filter by journey, module or test lane and search the original steps. It works offline.

## System at a glance

```mermaid
flowchart LR
    user[Analyst or admin] --> web[Browser]
    user --> tui[Terminal client]
    web -->|HTTP and Connect| server
    tui -->|HTTP| server
    subgraph Aster
      server[Server] -->|authorize and validate| core[Core rules and ports]
      server -->|browse| catalogs[Catalog adapters]
      server -->|execute| engines[Engine adapters]
      controller[Controller] -->|probe| engines
      controller -->|probe| catalogs
    end
    policy[Terraform policy file] -->|managed mode| server
    server <-->|identity and groups| idp[OIDC and Authentik]
    server <-->|notebooks| git[Git]
    server <-->|sessions| cache[(Valkey)]
    server -->|audit and runtime state| db[(PostgreSQL)]
    controller -->|health and retention| db
    catalogs --> metadata[Metadata services]
    engines --> sql[SQL backends]
    server -->|admitted context| ai[AI helper]
```

Arrows show runtime interactions. The controller runs independently. Managed shared settings come from the policy file. Private preferences and operational data have their own stores. The [storage guide](architecture.md) covers local fallbacks.

## Where a journey meets the code

A journey describes an outcome across owners. Follow the [placement guide](../CONTRIBUTING.md#where-behavior-contracts-live)
to put each component responsibility beside its definition, each shared rule
beside its module interface and each mechanic beside its implementation.
For example, a caller asks `QueryEngine` to execute a query. Only the Trino
adapter owns the decision to omit an unset `X-Trino-Routing-Group` header.
The journey checks what the user can run. Its index links to the rules without
copying them.

## Five entry points

Each parent is an executable example in the server harness. The server is where calls meet. A flow tag connects a parent to finer rules. A rule may serve several journeys. The examples use local fixtures, never a production credential.

| Start here | Intra-module rule | Inter-module evidence | Remaining boundary |
|---|---|---|---|
| [Run a query](../crates/server/features/journey-compute.feature) | [Core roles and grants](../crates/core/features/authorization.feature) | HTTP discovery → Connect execution → recorded engine call and audit. A [disconnected engine](../crates/server/src/catalog-query-admission.feature) receives no call even when granted. | The engine double cannot prove backend SQL policy. Exercise delegated Trino separately. |
| [Keep a notebook](../crates/server/features/journey-notebooks.feature) | [Core cell format](../crates/core/features/notebook-format.feature) | Connect save → temporary Git repository → HTTP read. A viewer's refused overwrite leaves the original SQL intact. | A real terminal-to-server journey remains open. |
| [Discover a table](../crates/server/features/journey-catalogs.feature) | [Core semantic rendering](../crates/core/features/semantic-models.feature) | Visible table → server detail → RPC contract rendering from a fixture catalog. | Check real adapter requests and token forwarding independently. |
| [Ask for help](../crates/server/features/journey-assistance.feature) | [Core contract selection](../crates/core/features/data-contracts.feature) | Server → catalog admission → captured helper request. The hidden catalog receives no request. The [personal registry](../crates/server/src/personal-helper-registration.feature) isolates editors and omits tokens. | Model quality and external endpoint availability require separate evaluation. |
| [Reach the service](../crates/server/features/journey-service.feature) | [Core session lifecycle](../crates/core/src/session-state.feature) | Mounted router → public health and private catalog login redirect. [Browser sign-in](../crates/server/src/browser-sign-in.feature) checks callbacks and session revocation with an in-process provider. | Real gateway, controller reconciliation and identity-provider behavior need their own tests. |

## Notebook boundaries

Follow [the notebook journey](../crates/server/features/journey-notebooks.feature) through these checks in the project shell.

| Contract | Binding and evidence |
|---|---|
| [Local saves](../crates/server/src/notebook-local-transaction.feature) | [Git store steps](../crates/server/tests/support/git_transaction.rs) inspect commits, staging and locks in a separate process. |
| [Team isolation](../crates/server/src/team-notebook-isolation.feature) and [private context](../crates/server/src/team-notebook-context.feature) | [Router steps](../crates/server/tests/support/team_isolation.rs) use local repositories, sessions and a loopback helper. Run `just team-browser-validation` to check Session and Personal requests in Chromium against controlled responses. |
| [Team Sync](../crates/server/src/team-notebook-sync.feature) | [Router steps](../crates/server/tests/support/remote_sync.rs) compare each owner's local commit with the remote ref and recover a notebook in an independent clone. |
| [Push-only Sync](../crates/server/src/notebook-remote-sync.feature) and [explicit Pull](../crates/core/src/workspace-checkout.feature) | `just bdd` checks the team route against an advanced remote ref. Local Git checkouts cover clean fast-forward, divergent histories and preservation of uncommitted edits. |
| [Workspace repositories](../crates/server/src/workspace-repositories.feature) and [checkpoints](../crates/server/src/workspace-checkpoints.feature) | `just bdd-fixtures` checks durable registration, owner isolation, checkpoint restore and explicit PR creation with disposable PostgreSQL, loopback Git HTTPS, fixture hosting and a real browser. |
| [Push recovery](../crates/server/src/sync-recovery.feature) and [repository ownership](../crates/server/src/team-repository-identity.feature) | `just notebook-sync-validation` checks concurrent ref changes, retries after a lost acknowledgement and duplicate repository IDs. |
| [Credentials](../crates/server/src/github-sync-credentials.feature) and [target verification](../crates/server/src/team-target-verification.feature) | Run both `just github-app-adapter-validation` for mocked GitHub identity and loopback HTTPS and `just notebook-team-target-validation` for persisted versions and audit records. |
| [UUID revocation](../crates/server/src/team-membership-revocation.feature) | `just notebook-team-target-validation` selects `postgres_team_target_route_refreshes_membership_on_every_workspace_request` in [the native suite](../crates/server/tests/notebook_isolation.rs). Requires disposable PostgreSQL and uses a fixture identity provider. |

Run `cargo test -p aster-server --test contracts -- --tags "@git-transaction or @team-isolation or @team-context or @team-sync"` for the 39 local examples. Production GitHub sync and live identity-provider behavior need separate evidence.

## Terraform-managed access

Aster reads the policy file at startup. Current group membership controls what each caller can see and do. Follow the same decision across these boundaries.

| Boundary | What to verify |
|---|---|
| [Startup](../crates/server/src/managed-access-startup.feature) | A missing file ends startup. A valid file allows readiness without the shared model registry or team Git. |
| [Admin and User](../crates/server/src/terraform-access.feature) | Inspect a read-only revision as Admin. Verify filtered choices as User, including direct requests and a conflicting grant in disposable PostgreSQL. |
| [Compute](../crates/server/src/managed-access-compute.feature) | Keep catalog and target pairs together. An outage or unprotected binding blocks dispatch. Preferences and audit survive policy changes. |
| [Personal helpers](../crates/server/src/managed-access-helpers.feature) | Capture an allowed chat. Refuse a different endpoint, SQL generation and compute without the corresponding grants. |
| [Managed MCP](../crates/server/src/managed-mcp.feature) | Both profiles receive managed AI settings and cannot register connections. Check the hidden Connections tab and absence of registry fetches with `just ai-registry-browser`. The [legacy registration contract](../crates/server/src/mcp-access.feature) applies only outside managed mode. |
| [Revocation](../crates/server/src/managed-access-replacement.feature) | Retain the session and private stores across router replacement. Retry saved choices and confirm a pending action after revocation. |
| [Trino](../crates/server/tests/managed-access-trino.feature) | Use the [live route test](../crates/server/tests/trino_policy_live.rs) to verify the engine denies a fully qualified payroll read through the permitted sales catalog. |

Run `cargo test --workspace --test contracts -- --tags @managed-access` in the project shell for the 15 local scenarios. The startup process and the in-process requests share policy bytes. The latter use verified session fixtures and a substitute identity provider. The [browser check](../tests/access-compute-browser.py) exercises the picker against controlled responses.

Run `just trino-data-policy-validation` separately for the engine policy scenario. The [fixture](../tests/trino-data-policy.py) owns its containers and disposable credentials. It checks a permitted payroll read as the fixture administrator before testing Alice's denial. The managed router uses sales on east with polaris as the native catalog. Both REST and Connect must return permitted Iceberg rows and deny the cross-catalog query without returning payroll rows.

## Local end-to-end environments

Run these from the repository root inside `devenv shell`. Start with
`just e2e-check` for checks of the launcher, manifest rendering and probe
assertions without a cluster. A clean checkout downloads the locked Valkey
chart through `just chart-lint`. Local `just ci` runs these checks through
`just bdd-tooling`.

| Command | Infrastructure and checks |
|---|---|
| `just e2e` or `just e2e starrocks` | Run [StarRocks caller checks](../tests/e2e/starrocks/caller-access.feature) first. Authentik, Polaris and RustFS supply identity, catalog and private ODCS storage. Trino seeds TPC-H. Reserve loopback ports 8080 and 19000. |
| `just e2e compute` | Build Aster locally and run [live backend checks](../tests/live-backends.sh) for Trino Gateway routing, Spark Connect, StarRocks, grants and audit. |
| `just e2e catalog` | Run the existing Compose Delta prerequisite, then seed a new Polaris Iceberg table on RustFS. Compare [Aster browsing, ordered rows and snapshot IDs](../tests/e2e/catalog/probe.py) across Trino and Spark. This uses unprotected bindings. |
| `just e2e benchmark` | Load the local server image, deploy [Authentik and benchmark Trino](../tests/e2e/benchmark/devspace.yaml), generate disposable identities, mount the pinned contracts and exercise the notebook browser flow. Reserve loopback ports 8080, 18090 and 19001. |

The [launcher](../tests/e2e/run.sh) creates a private kubeconfig and a random
Minikube profile per run. Compute and catalog share the development
[DevSpace backend pipeline](../devspace.yaml). Allow 8 CPUs, 32 GiB RAM and
outbound access to public images, Helm charts and Maven. Override resources
with `ASTER_STACK_CPUS` and `ASTER_STACK_MEMORY` (MiB). Use rootless Podman
or set `CONTAINER_ENGINE=docker` for a Docker daemon. Catalog also needs
`docker compose`. On a rootless bridge without registry access, the launcher
tries Podman's pasta helper inside the new node. It leaves host NAT unchanged.

Success requires the suite and cleanup to finish. On cleanup failure use the
printed recovery command for that profile. Cluster volumes and local test
evidence are disposable. Download caches and the benchmark image may remain.
These environments do not establish protected Spark delegation, storage
denials, production access or completion of the draft contracts.

## Browser checks

Both `just ci` and the GitHub test workflow run the team and AI registry
browser checks in addition to the Cucumber suites. Run
`just team-browser-validation ai-registry-browser` for focused feedback.
The project shell disables GL in its test Chromium launcher to keep
headless frames advancing on hosts with GPU drivers. The tests exercise
DOM events and request payloads. They do not measure GPU rendering or
contact production providers.

## From a change request to a failing example

Suppose an editor knows the name of a compute target absent from their picker.

1. **Gather evidence.** Trace the current picker and direct request to their authorization checks. Record the observed status, engine calls and audit events. Then map the rule. An editor needs the engine grant. Write a permitted example for Alice and a refused example for Bob. Ask separately how managed catalog pairs affect the decision. Keep open questions outside executable scenarios.
2. **Write the journey first.** In the [compute journey](../crates/server/features/journey-compute.feature) Bob sends the request directly. Expect refusal, zero engine calls and a refused audit event. A hidden picker alone cannot satisfy the example.
3. **Decompose by owner.** Exercise the [grant](../crates/core/features/authorization.feature) with no IO. Pin [routing and audit](../crates/server/features/query-authorization.feature) and [protocol errors](../crates/server/features/rpc-surface.feature) at the server. For adapter changes verify the outgoing request with a recording peer. For restricted data verify permitted and denied SQL on the same backend identity.
4. **Bind and observe failure.** Add the smallest step to the owning runner. Record the failing assertion, command and expected outcome. An undefined step proves missing wiring. It cannot establish a product regression. Implement the rule and rerun the same example with its positive control.
5. **Check the whole path.** Regenerate the index with `just bdd-map`. Run `just bdd` and `just ci` inside `devenv shell`. Include the changed journey, module rules, boundary evidence, exclusions and any live target in the PR.

```mermaid
sequenceDiagram
    actor Bob
    participant S as Server
    participant P as Core policy
    participant E as Engine port
    participant A as Audit
    Bob->>S: Run query on known target
    S->>P: Resolve role and applicable grant
    alt denied
        P-->>S: Refuse
        S->>A: Record refusal
        S-->>Bob: 403 on HTTP
    else admitted
        P-->>S: Permit
        S->>E: Submit query
        E-->>S: Result or backend refusal
        S->>A: Record outcome
        S-->>Bob: Return outcome
    end
```

## Module ownership

Cargo dependency direction differs from the runtime arrows. Both adapters depend on core. Server and controller depend on the adapters and core. TUI depends on core and talks to the server over the network.

| Owner | Detailed contracts | Public seam and test |
|---|---|---|
| [Core](../crates/core/src/lib.rs) | [Rules, access, state and serialization](../crates/core/features) | Pure types and in-memory ports in [features.rs](../crates/core/tests/features.rs) |
| [Server](../crates/server/src/lib.rs) | [HTTP, RPC, web, Git, AI and policy](../crates/server/features) | [Router harness](../crates/server/tests/contracts.rs), [proto](../proto/aster.proto) and separate browser tests |
| [Catalogs](../crates/catalogs/src/lib.rs) | [Discovery and observations](../crates/catalogs/src) | [Provider fixtures](../crates/catalogs/tests) exercise actual adapter requests |
| [Engines](../crates/engines/src/lib.rs) | [Execution and pool behavior](../crates/engines/src/query-routing.feature) | [Backend tests](../crates/engines/tests) exercise credentials and data policy |
| [Controller](../crates/controller/src/main.rs) | [Reconciliation](../crates/controller/src/controller-reconcile.feature) | Observe health snapshots and retention in disposable PostgreSQL |
| [TUI](../crates/tui/src/main.rs) | [Terminal workflows](../crates/tui/src/terminal-client.feature) | Drive client state locally and check wire compatibility with the server |
| [Repository](../justfile) | Tooling, charts and stack | [Shell, Python and live checks](api-and-tests.md) |

## From the definition to the test

The [session interface](../crates/core/src/state.rs) and [session contract](../crates/core/src/session-state.feature) share a directory. The [core runner](../crates/core/tests/features.rs) also runs existing contracts in [features](../crates/core/features). Within the server, follow [browser binding](../crates/server/src/oidc-browser-binding.feature) to the [OIDC steps](../crates/server/tests/support/oidc_browser.rs), or [image isolation](../crates/server/src/catalog-assets-isolation.feature) to [catalog steps](../crates/server/tests/support/catalog_assets.rs). The [legacy namespace example](../crates/server/src/catalog-legacy-navigation.feature) exercises the tree and detail requests in the same router harness.

The workspace gate runs native cases alongside Cucumber, including Chromium checks in the project shell.
For focused checks run `just notebook-ai-browser` for [editing](../crates/server/assets/notebook-editing.feature),
`just legacy-engine-browser` for autosave and [cell controls](../crates/server/assets/notebook-cell-controls.feature),
or `just catalog-navigation-browser` for [catalog navigation](../crates/server/assets/catalog-navigation-ui.feature).
These use disposable fixtures. They do not establish live provider access.

Use the [placement guide](../CONTRIBUTING.md#where-behavior-contracts-live) for component, module and implementation files. Run `just bdd-explore` after a move. Search for the scenario title and check that its path occurs once.

## Contract placement

Group the files for a capability with one shared `@capability-<name>` and
the same `@flow-<journey>` tags on each feature. Each file describes one
level. Its definition tag names a regular file in that directory.
Use the [contract hierarchy](../crates/server/tests/contract-hierarchy.feature)
as a module-only example. The [generated placements](behavior-index.md#contract-placement)
link each classified rule to its owner.

| Capability | Definition tag | Example |
|---|---|---|
| A small promise | `@module-behavior_map.rs` | A contributor can trace a rule to its definition. |
| A substantial change | `@component-Chart.yaml` | A release carries the approved grants to the server. |
| Its interface | `@module-main.tf` | Terraform publishes exactly the requested grants. |
| Its mechanics | `@implementation-server-deployment.yaml` | Each release pins the mounted policy bytes. |

An implementation needs its module. A component needs both its module
and implementation. Separate the contracts even if they share a definition.
The inventory checks these relationships. Reviewers still check whether a
change is substantial and whether the tests actually exercise the handoff.

The [legacy paths](../tests/bdd-legacy-placements.txt) have no verified
placement level. Remove a path when classifying or retiring it. Never
add an exception for a new file. A journey crosses owners and remains
separate from the placement levels.

## Reading the index

The [map test](../crates/server/tests/behavior_map.rs) parses Gherkin through Cucumber, checks links and counts example rows. The [index](behavior-index.md) describes selection. Only runner results establish execution.

- **journey** uses `@contract @journey @flow-<name>` on a server feature. Give each flow one parent. Write separate scenarios for distinct outcomes.
- **module** uses `@contract @flow-<name>` on detailed features. This execution lane includes every non-journey Cucumber contract, regardless of placement level. The current Cucumber runners cover core and server. Each current flow needs both. A new owner needs a real runner, workspace registration and an update to the map check.
- **tooling-bound** links a chart or Terraform scenario to one `@test-<name>`. Run `just managed-deployment-validation` for these cases. The [fixture](../tests/managed-deployment.py) compares the index to its fixed test list. `just bdd` alone cannot establish a Terraform or Helm result.
- **rust-bound** scenarios use `@contract @native @flow-<name>` on the feature and one `@test-<exact libtest name>` per scenario. The generated list links each scenario to a unique Rust test. Both `just bdd` and `just ci` require a single passing result for every listed name. Include its Cargo target in the BDD recipe. Browser and MCP checks use the server Cucumber runner, which verifies each fixture's individual success marker.
- **repository-bound** uses `@contract @native @tooling` and one `@test-<name>` per scenario. `just bdd-tooling` compares the complete set of `TOOLING_PASS` results against the index. It runs locally in `just ci`. The [workflow](../.github/workflows/test.yml) leaves container and kubeconform checks local. Chart validation skips only ServiceMonitor in two optional renders because the Kubernetes schemas exclude this custom resource.
- **e2e-bound** uses `@native @e2e` and a named checkpoint per scenario. The launcher compares the completed cases with the index. Start with `just e2e starrocks` for caller permissions. Run `just e2e compute` for the live backend contract, `just e2e catalog` for shared Iceberg identity and `just e2e benchmark` for persistent notebooks.
- **fixture-bound** adds `@fixture` to a native contract. Run `just bdd-fixtures` with Podman, Docker Compose and the project shell. The runner checks each indexed test name against completed checks, including disposable PostgreSQL, Valkey, Spark Connect, Polaris with Delta, and the Trino policy stack on loopback. It also builds the [Compose stack](../compose-startup.feature) in a disposable project, probes the server and exercises browser and Git handoffs. The Spark client downloads its pinned Maven dependencies into a disposable cache. Image downloads may be required. These checks run separately from `just bdd` and do not establish production permissions.
- **draft** lacks a Gherkin binding. Equivalent unit tests may already exist. The [migration list](../tests/bdd-backlog.txt) records the existing files outside direct Cucumber execution by content digest. A changed file requires migration. Delete its entry when bound. Never regenerate the list to hide a failure.

For quick feedback use `cargo test -p aster-server --test contracts -- --tags @journey`. A filtered run can select zero scenarios or override normal selection. Inspect the summary and always run the unfiltered gate. Workspace CI includes the inventory and both Cucumber binaries. The tag link establishes ownership. Review the actual assertions for semantic agreement. The [execution check](../tests/check-bdd.sh) compares the complete summary counts to the index. A successful `just bdd` covers Cucumber and Rust bindings. Run `just bdd-complete` to check the stronger requirement that no feature remains outside the bindings.

## Why this workflow

- [C4 diagrams](https://c4model.com/diagrams) separate the system context from implementation details. A [dynamic view](https://c4model.com/diagrams/dynamic) shows one decision where call order matters.
- [Cucumber Example Mapping](https://cucumber.io/docs/bdd/example-mapping/) separates rules, examples and unresolved questions. [Gherkin](https://cucumber.io/docs/gherkin/reference/) turns settled examples into observable scenarios.
- [Pact's testing scope](https://docs.pact.io/getting_started/testing-scope) distinguishes consumer expectations from provider verification. Aster can use the same separation with existing Rust ports and HTTP fixtures.
- [Cucumber Rust](https://docs.rs/cucumber/0.23.0/cucumber/struct.Cucumber.html#method.fail_on_skipped_with) supports failing skipped steps. Both Aster runners enforce this on every selected example.
