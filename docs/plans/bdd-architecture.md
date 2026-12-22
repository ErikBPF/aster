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

`just bdd-complete` exited 1 with 45 files outside the Cucumber suites. The 315 remaining draft cases span 33 files. The other 12 files have separate checks for 42 cases. Keep this distinction visible while migrating the next capability. Start with [managed access](../../crates/server/features/terraform-access.feature) and its engine handoff. The [MCP draft](../../crates/server/features/ai-mcp-connections.feature) still assumes writable administration. Resolve that assumption against Terraform-only shared settings before implementing its scenarios.
