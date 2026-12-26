# BDD-first architecture • discovery and delivery

## Original request

> lets build a architectural birds eye view of aster project. Lets search on the web for workflows that help on this mapping. We want to make aster a BDD first project. We define high level features that must be followed per modules and those have their internal .features that explain more detailed behavior. All bdds must be turned into test and validated intra module and inter module

## Direction

Start at the [journey map](../bdd.md). Each high-level feature has concrete outcomes, the [index](../behavior-index.md) identifies its module contracts and a separate migration list exposes incomplete work. Journey names remain stable if a handler moves. A module can serve several journeys.

## Discovery at d85aa4a

The workspace has six crates. The original 74 files contain 496 scenarios including three outline definitions. Their eight rows bring the original total to 501 cases. Core and server use Cucumber. Other files cover adapters, controller, TUI, tooling and live environments. Some have separate native tests and some are drafts. A file count cannot establish execution. The pre-change server run skipped a catalog step and three examples owned by separate runners.

Product needs stable journeys despite changes to crate layout. Developers need local rules at the owning boundary. Operators need a distinction between a local port double and a live service. A working local harness should catch mismatches on both sides of a boundary without making a developer log into a cluster. The proposed map links user outcomes to local rules and observable handoffs, with separate evidence for deployed dependencies.

## Delivery plan

1. Inventory every contract and identify module ownership. First reject an unlisted draft and a disconnected journey. Then make the map a workspace test so changes cannot silently escape CI.
2. Exercise detailed core rules and high-level server journeys. Demonstrate an undefined step failing the runner, fix the catalog setup and assign separately tested examples to their actual lane. Run both suites without tag filters.
3. Repeat by capability until every scenario is driven by a binding. Preserve original examples and use a counterexample at the actual seam before claiming new coverage. Run the independent fixture and the cross-module journey before removing each gap. A live test needs an authorized target.
4. Revert the harness and map together if they block legitimate CI. Keep existing module tests and the inventory of missing evidence.

## Migration sequence

Migrate by user impact. The counts below describe the initial 322 draft cases. The generated index remains authoritative after migration starts. Each slice adds the local assertion and boundary observation before retiring the corresponding backlog entry. The commands in the last column identify existing fixtures to reuse. They do not establish complete coverage.

| Flow | Draft cases | Local invariant and boundary observation | Starting checks |
|---|---:|---|---|
| Compute | 48 | Check managed grants and engine selection. Send a stale choice through REST and Connect. Observe refusal before dispatch, then prove allowed and denied reads against delegated Trino. | `just access-compute-validation`, `just trino-data-policy-validation` |
| Assistance | 82 | Resolve model and action grants. Revoke before confirmation and inspect outbound helper calls. Check isolation between conversations. | `just access-ai-validation`, `just odcs-context-boundary-validation` |
| Catalogs | 57 | Check native identifiers, credentials and page limits in each adapter. Trace a visible and a hidden table through the server. | `just trino-catalog-check`, `just odcs-catalog-quality-validation` |
| Notebooks | 108 | Check revisions, failed commits and actor isolation. Send competing saves from browser and terminal and inspect the final Git tree. | `just notebook-validation`, `just notebook-isolation-validation` |
| Service | 27 | Check session expiry and controller retention. Observe gateway login refusal and a disposable database outage followed by recovery. | `cargo test -p aster-controller`, `just db-search-path-check` |

The other 39 cases outside direct bindings have separate Rust, tooling, PostgreSQL or live checks. Pair each assertion with its scenario before retiring that row. Keep live target selection explicit. A mocked response cannot certify the deployed policy.

## Review evidence

A deliberately incorrect expected status for Bob failed with 403 against the working router. The original catalog setup skipped a Given step that only had a When binding. Its detail action already loads the namespace, so the redundant setup was removed. Unfiltered execution now checks the subsequent refusals. A missing step marked `@allow.skipped` also failed. Temporary checks rejected an unlisted draft, an edited legacy contract and a removed module link.

Independent review found that matching tags alone could conceal a filtered run. The wrapper checks every runner summary against parsed counts. A zero run and a skipped case both failed the wrapper. The assistance journey now exercises a single request from user prompt to captured outbound content and asserts no read from the hidden catalog. The browser explorer passed filtering, search, expansion and layout checks at 390 and 1200 pixels.

## Feedback

Working defaults for this checkout are a journey-first hierarchy and a ratchet on existing gaps. Full conversion remains the acceptance goal. No publishing or deployment is implied.

## Verification on feat/bdd-architecture

The new journey and module structure spans 79 files and 507 concrete cases. Local `just bdd` and `just ci` both observed 31 core and 115 server scenarios passing, with zero Cucumber skips. Workspace Rust tests reported 390 passes and 46 ignored. The first CI run reached the chart tests without the Valkey dependency. Moving the existing dependency build in `chart-lint` ahead of the render checks fixed the ordering. The full rerun passed. Two schema checks skipped resources. Disposable `just db-search-path-check` passed separately.

`just bdd-complete` correctly failed on 47 remaining files. No deployment, external backend validation or claim of complete conversion. The independent passes covered the discovery plan, selection rules, journey examples and evidence limits. Local receipts include `/tmp/aster-bdd-full.log`, `/tmp/aster-bdd-ci2.log` and `/tmp/aster-bdd-postgres.log` and are temporary.

## Placement feedback

> lets explore how to embody the following file to our flow. We just need to change recomendation to make .feature files be rested allongside the code that they represent. Component level should be on component definition, module where the module interface is definend and implementation right alongside the code itsef

The [contributor guide](../../CONTRIBUTING.md#where-behavior-contracts-live) now recommends co-location at three levels. The engine manifest, the core `QueryEngine` trait and the Trino header builder illustrate distinct owners. The journey stays the cross-module check. This revision changes documentation only. The current map, explorer, recipes and Cucumber entry points still depend on the existing paths. Moving files requires coordinated discovery changes and matching scenario counts.

## Pilot on `2690cff`

> Keep the contract discoverable. Move it with the runner when migration is in scope.

> Require separate .feature files for each level, even in the same directory.

The original placement note above records the earlier documentation pass. The pilot now changes discovery. The four upstream commits since the original snapshot add display-name coverage and the image-build contract. At `2690cff` the pilot covered 80 files and 516 concrete cases. After rebasing onto `9445344`, the [inventory](../behavior-index.md) includes five additional bound catalog cases and one additional browser draft, for 522 cases. The contract locations below also link to the accepted scenario titles.

| Owner and level | Contract and binding | Observable result |
|---|---|---|
| Core session interfaces in [state.rs](../../crates/core/src/state.rs), module | [Session state](../../crates/core/src/session-state.feature) → [core runner](../../crates/core/tests/features.rs) | All nine examples move together. Revocation and expiry refuse access and a handshake works once. |
| Server catalog detail in [lib.rs](../../crates/server/src/lib.rs), module | [Legacy selection](../../crates/server/src/catalog-legacy-navigation.feature) → [router steps](../../crates/server/tests/contracts.rs) | Follow the returned tree token to detail and verify the selected schema. |
| Server [asset store](../../crates/server/src/catalog_assets.rs), implementation | [Image isolation](../../crates/server/src/catalog-assets-isolation.feature) → [store and HTTP steps](../../crates/server/tests/support/catalog_assets.rs) | Reject checkout escapes, keep siblings private and distinguish a nested schema from a table. |
| Server [login callback](../../crates/server/src/web.rs), implementation | [Browser binding](../../crates/server/src/oidc-browser-binding.feature) → [OIDC steps](../../crates/server/tests/support/oidc_browser.rs) | A foreign callback cannot consume a login. A matching attempt clears its binding. Forwarded headers cannot set transport policy. |

### Discovery and verification

A three-file fixture gave one case with the old core runner and three after recursive discovery. The old explorer rejected the new session path. The revised loader rendered it and rejected traversal and symlink inputs. A duplicate scenario across a feature and its rule escaped detection before the inventory assertion. The regression now passes. Swapping the two runner totals formerly passed. [Repository checks](../../tests/repo-setup.sh) now reject swapped, skipped, empty and missing results.

`just bdd-explore`, `just features` and `just repo-check` passed. A local Chromium check exercised search for the moved session path, compute journey selection, draft filters and layout at 390 and 1200 pixels. The new bindings characterize existing behavior. No pre-implementation failure was established for the original product changes. The historical asset replay failed during setup and provides no behavior evidence.

Review identified a mismatch between the browser and a draft selection step. The browser uses the token from the selected tree entry. The step now follows that token instead of constructing a request from the display name. Check the unfiltered workspace results as well as the focused cases. Roll back a move together with its binding, links, inventory and discovery changes.

### Integrated results

On `feat/bdd-pilot` based on `2690cff`, the focused server runs for `@catalog-assets-isolation`, `@legacy-navigation` and `@oidc-browser` passed seven scenarios and 28 steps. The catalog journey passed seven steps. An out-of-shell catalog run lacked Playwright. In the project shell, `just ci` passed with 34 core and 125 server Cucumber cases, including all six journey examples, and emitted `BDD_BOUND_OK`. The workspace also reported 389 passing Rust tests and 46 ignored. Two chart renders each skipped one resource during schema validation. Docker and remote test command changes were checked with `just --dry-run` only. No live provider or engine proof follows from this run.

`just bdd-complete` exited 1 with 45 files outside the Cucumber suites. The 315 remaining draft cases span 33 files. The other 12 files have separate checks for 42 cases. Keep this distinction visible while migrating the next capability. Start with [managed access](../../crates/server/src/terraform-access.feature) and its engine handoff. The [MCP draft](../../crates/server/features/ai-mcp-connections.feature) still assumes writable administration. Resolve that assumption against Terraform-only shared settings before implementing its scenarios.

## Managed access pilot

### Scope and ownership

The previous snapshot at `2690cff` listed 15 draft cases in `crates/server/features/terraform-access.feature`. All original scenario titles and steps moved intact. The [boundary map](../bdd.md#terraform-managed-access) links the active paths. Admin visibility belongs to the server interface. Startup, grant resolution, helper dispatch and revocation have separate contracts next to the server code. The cross-catalog case sits beside its live test definition and runs through the disposable Trino gate. No production behavior or policy setting changed.

### Local checks

In `devenv shell`, `cargo test --workspace --test contracts -- --tags @managed-access` ran 14 scenarios and 65 steps successfully. The [Admin and User bindings](../../crates/server/tests/support/managed_admin.rs) seed a conflicting grant in a fresh PostgreSQL database. They verify page contents, API choices, actual requests and refusal before dispatch. Eight existing backend identity tests passed separately. The [browser fixture](../../tests/access-compute-browser.py) passed with controlled API responses. It does not render the exact router session from the Rust suite.

The first saved-choice test sent a chat without first saving the helper. The preference was absent. The revised setup calls `PutNotebookHelper` and saves the engine before replacing the policy. The same verified session now retries both identifiers against fresh routers. This exercises retained in-memory stores. It does not establish storage durability across a host restart. A seeded pending action remains unreserved and the model receives no further request. Managed startup disables the MCP registry, so this is evidence about the confirmation boundary only.

The [startup test](../../crates/server/tests/support/managed_startup.rs) launches the server with isolated environment variables. A missing policy ends the process even with a configured legacy grant. A valid policy permits readiness without optional registries. The subsequent Admin and chat checks load the same policy bytes in separate router fixtures with synthetic identities. No live Authentik login or Terraform apply ran.

### Engine check and limits

The initial fixture lacked a payroll catalog. A configuration assertion for that catalog failed and passed after adding an in-memory connector. This is fixture evidence. No new product RED is claimed. `just trino-data-policy-validation` passed with a synthetic salary row readable by the fixture administrator. Alice read allowed Iceberg rows and received Trino access denials for payroll and TPCH via REST and Connect. Neither response exposed result rows or the marker. Bob was denied the same Iceberg read. The test verified all eight audit outcomes.

After rebasing onto `9445344`, the inventory has 85 files and 522 cases. Of those, 301 remain drafts. Keep the live test separate from the unfiltered workspace count. Roll back each move with its test binding, inventory entry and links. No production rollback is required.

### Workspace verification

Before the rebase, `just ci` passed with 34 core and 139 server scenarios, including all six journeys. All 712 steps passed. Native tests reported 391 passes and 46 ignored cases. Two chart renders skipped one resource each during schema validation. `just bdd-complete` still fails on 45 files outside direct Cucumber execution. These comprise 32 draft files and 13 files with separate checks, including the new Trino case. The independent review confirmed the 15 original scenarios were preserved verbatim. Chromium verified the updated inventory, filters and search. No production deployment ran.

After rebasing on `d4538f2`, the managed access run passed all 14 cases and 65 steps. The backend identity suite passed all eight tests. The disposable Trino run passed the adapter and route checks, including payroll denial. The compute browser check and the explorer checks passed. The index now records 178 Cucumber cases, 43 cases with separate checks and 301 drafts. These focused runs do not establish a full workspace pass at this revision.

## Browser validation on 2026-12-26

Seed: “continue with improvements”

The project shell now passes `--use-gl=disabled` to its test Chromium.
The same visible page received an animation frame with this flag alone.
This leaves production browsers unchanged. The team fixture also needed
the notebook toolbar, context controls and composer attachments. It now
uses the application cell template and selects the model through the
visible picker. Both workspaces passed Save, Sync, helper and chat checks.

Three assertions in `tests/repo-setup.sh` failed before adding the
browser commands to the local gate and GitHub workflow. They passed
afterward. The tooling digest for `features/repo-setup.feature` records
these additional checks against the same two existing scenarios.

`just repo-check features team-browser-validation ai-registry-browser`
passed on the isolated browser change, including 37 registry flows.
The fixtures use controlled responses. Hosted CI remains unverified.

### Browser CI follow-up

[Run 52000372738](https://github.com/ErikBPF/aster/actions/runs/52000372738)
on `832360c` timed out navigating during import cancellation. The previous
check could read the unchanged draft before the asynchronous file read
reached its confirmation prompt. Wait for the actual dialog and dismiss
it once before checking the draft. All 37 flows passed locally with
`just ai-registry-browser`. The timeout alone cannot establish its cause.

## Managed MCP settings

The [managed registry contract](../../crates/server/src/managed-mcp.feature)
covers both profiles. Registration was already refused. Chromium first
showed the legacy Connections control in managed mode. The same assertion
passed after hiding it and suppressing the registry fetch. This change
only affects AI settings. Legacy MCP and pending chat turns retain their
existing behavior. No policy, entitlement or data migration is involved.

The isolated branch passed the behavior map, all 15 `@managed-access`
scenarios and all 38 flows in `just ai-registry-browser`.

## Notebook persistence and isolation

Seed: “do as recomended. Check that global agent flow is also being used on codex”

PL at `28574c1`. Keep the existing notebooks journey as the cross-client
contract. The Git store owns local transactions and administrative locks.
The team router owns workspace selection and recovery. No live repository writes or migration of private settings.

IP. Keep the original scenario text for migrated notebook cases. Move
local transactions beside gitstore.rs, bind through the public store in
tests/support and assert file, revision, index and independent process
outcomes. Verify isolation through the router and real local repositories.
Run focused
Cucumber tags and verify the counts before accepting BDD_BOUND_OK from
`just bdd`. Check native regressions and `just ci`. An unbound case or a
new assertion failure is evidence about the test or contract it exercises,
not retroactive product RED. Retain the existing native tests.

### Binding results and review

The [notebook checks](../bdd.md#notebook-boundaries) cover 29 local cases
and one PostgreSQL case. Comparing scenario bodies against `28574c1` as
a multiset after stripping draft tags confirmed all 30 exactly once.
`just bdd-map` passed and the index records 271 remaining drafts.
The migration does not claim a product failure for pre-existing behavior.
The local runner first rejected missing bindings for 11 transaction, 13
isolation and five context scenarios. The PostgreSQL case extends the
existing native test with a helper call counter and an explicit selection
check. The three team routes passed on a disposable PostgreSQL 17 instance.

Independent review found that development sessions and distinct UUIDs
across Alice's logins weakened the examples. The bindings now use verified
editors with stable identities. The browser fixture checks both helper
request headers and the selected workspace for Save, Sync and chat.
A restart check caught premature temporary directory cleanup. The fixture
now outlives the reopened Git store.

The workspace server runner with
`--tags "@managed-access or @team-isolation or @team-context or @git-transaction or @journey"`
passed 50 scenarios and 224 steps. The native notebook suite passed 27
and ignored seven external cases before the separate PostgreSQL run.
`just trino-data-policy-validation` passed the positive read and payroll
denial through the adapter and managed router. The fixtures establish no
production grants or deployment. Formatting, Clippy, provider inventory,
repository checks and relative links passed.

The full PostgreSQL recipe `just notebook-team-target-validation` passed
nine tests. Concurrent Cargo rebuilds exposed a separate Git probe issue
in the initial full runs. Launching the runner from a temporary hard link
and removing the link before the child probe reproduced all three failures.
Launching the running executable via `/proc/self/exe` on Linux brought that
same run from 8/11 to 11/11. Other platforms retain the original executable
lookup. The 50 focused scenarios passed again.

The first `just ci` exited 143. Its retry used the earlier probe and
failed three Git steps and two ODCS browser steps. After the probe fix,
`just bdd` passed 34/34 core and 172/174 server cases. Both remaining
failures were Playwright click timeouts in `odcs-s7-bound.feature`.
The team browser also timed out on Save. The registry run passed the
managed case before stalling at the compact composer viewport check,
which reproduced on unchanged main. A blank visible page received no
animation frame in two seconds with either Chromium build.

`devenv shell -- just ci` passed locally, including 34 core and 174 server
scenarios (871 steps), both ODCS browser cases, both team workspaces and
38 AI registry flows. The browser checks use controlled responses for
team and registry requests. GitHub execution and hardware acceleration
remain unverified. The 271 draft cases remain outside this result.

### Remote sync and recovery

Seed: “continue”

At `28574c1`, the 17 scenarios in `crates/server/features/notebook-remote-sync.feature`
were drafts. The team route calls `sync_local_fixture` with a server-owned
branch. The Git store checks ancestry, records push intent, leases the ref
and rechecks its revision. A clean remote advance currently returns a
conflict. The separate durable Pull action does not establish automatic
refresh for team Sync.

Plan. Use the authenticated team router and disposable bare repositories
for ownership, default branches, independent recovery and failure cases.
Bind repository ID validation and journal races beside the Rust code that
owns those checks. Compare all scenario bodies to the original and run
the focused bindings, native tests and unfiltered workspace gate. A local
push cannot prove GitHub installation permissions, remote branch protection
or deployed credentials.

**Binding evidence.** Before the new steps, all ten `@team-sync` cases
failed discovery with undefined steps. That establishes a binding gap.
There was no failing product assertion for this migration. The [notebook
checks](../bdd.md#notebook-boundaries) now pass all 39 focused Cucumber
examples (161 steps), including those ten. Comparing scenario bodies
against `28574c1` found all 17 exactly once across the ten router examples,
six native examples and one remaining draft.

**Review and recovery.** The first draft could miss swapped branch owners.
The revised check compares each authenticated owner's local ref and commit
to the corresponding remote and checks that unrelated repositories stay
unchanged. `just notebook-sync-validation` passed 15 tests, including an
advance between fetch and push and a checkout reopened after a lost
acknowledgement. `just github-app-adapter-validation` passed ten tests,
including a cross-host redirect over loopback HTTPS. The nine disposable
PostgreSQL tests in `just notebook-team-target-validation` passed, including
the unchanged target and audit trail after rejected updates.

**Limits.** The router denies promotion through Sync. The separate adapter
tests cover explicit pull request retries. These fixtures do not exercise
a deployed GitHub policy. No Sync runtime change or data migration was
needed. Keep the [clean advance draft](../../crates/server/features/notebook-remote-sync.feature)
open until the team decides whether Sync should refresh a clean editor
or remain push-only. Check the team router and browser together when
binding that decision.

**Final validation.** `just bdd-map` regenerated the index. `just ci`
passed locally with `BDD_BOUND_OK`, 34 core and 184 server scenarios
(916 steps), including six journeys. The 255 remaining draft cases are
outside that result. The separate native recipes above ran locally.

### Helper isolation review

[PR 42](https://github.com/ErikBPF/aster/pull/42) at `2aa1e6e` lacked a
pre-existing legacy choice. A stale runner from another checkout failed
discovery. After rebuilding, the precondition failed with `None` instead
of `Some("alpha")`. Seeding Alice's choice for `base` lets the test check
three empty workspace selections before writing explicit choices, then
verify that the denied request leaves the legacy value unchanged.
All five `@team-context` examples and six native `workspace_private_context`
tests passed, as did workspace Clippy. The failure concerned test setup.
No production fallback was observed or changed.
