# Provider matrix

External domains use ports in `aster-core`; the team Git verifier is local to
`aster-server`. Provider selection is by configured name or explicit opt-in,
and unknown store, engine and catalog names are refused at startup.

`tests/provider-matrix.sh` (run by `just ci`) enforces this file: every
`pub trait` in the workspace must appear in the table below, every feature path
must exist, and every selection site must refuse unknown names.

## Abstracted domains

| Domain | Trait | Providers | Selected by | Contract |
|---|---|---|---|---|
| Query engine | `QueryEngine` (`crates/core/src/engine.rs`) | `trino`, `spark` (Spark Connect), `starrocks` (FE HTTP SQL API) | `engine_from_config` on the `kind` field of `ASTER_ENGINES`; protected Trino needs token-file/CA-file paths or `passthrough` and a protected catalog binding; StarRocks accepts a Basic credential or a verified provider Bearer token | `crates/engines/src/query-routing.feature`; live `tests/live-backends.sh`; `tests/trino-data-policy.py` gate |
| Catalog | `Catalog` (`crates/core/src/catalog.rs`) | `polaris`, `trino` (native metadata), `cube` (semantic layer, read-only), `openmetadata` (metadata source, read-only), `nessie` (stub), `unity` (stub), `mock` (demo) | `catalog_from_config` on the `kind` field of `ASTER_CATALOGS`; `catalog` carries the warehouse/prefix, exact Trino catalog alias (required), Cube base path, or OpenMetadata database filter | `crates/catalogs/src/polaris-browsing.feature`, `crates/catalogs/src/trino-catalog.feature`, `crates/catalogs/src/cube-browsing.feature`, `crates/catalogs/src/openmetadata-browsing.feature` |
| Notebook store | `NotebookStore` (`crates/core/src/notebook.rs`) | `git` | `providers::notebooks` on `ASTER_NOTEBOOK_STORE` | `crates/server/features/notebooks.feature` |
| Notebook ownership | `NotebookOwners` (`crates/core/src/notebook.rs`) | `postgres`, `memory` | `providers::metadata` on `ASTER_METADATA_STORE` | `crates/server/features/notebook-ownership.feature` |
| Team Git verifier | `TeamGitVerifier` (`crates/server/src/team_git.rs`) | GitHub App, disposable fake | `ASTER_TEAM_GIT_ENABLED=1` selects the App-backed team target route with PostgreSQL and a server-owned team policy; workspace activation remains off | `crates/server/src/team-membership-revocation.feature` |
| Secret store | `SecretStore` (`crates/core/src/secrets.rs`) | `env`, `memory` | `providers::secret_store` on `ASTER_SECRET_STORE` | `crates/core/features/secrets.feature` |
| Identity provider | `IdentityProvider` (`crates/core/src/identity.rs`) | `oidc` (Authentik and Keycloak differ only in configuration), `none` | `providers::identity` on `ASTER_IDP_KIND` | [OIDC startup](../crates/server/src/oidc-sign-in.feature), [browser sessions](../crates/server/src/browser-sign-in.feature) and [group mapping after verification](../crates/server/src/provider-group-roles.feature) |
| Current identity | `CurrentIdentityProvider` (`crates/core/src/identity.rs`) | Authentik API adapter, mutable fake in tests | `ASTER_AI_AUTHORITY_ENABLED=1`, `ASTER_SHARED_MODEL_AUTHORITY_ENABLED=1`, `ASTER_TEAM_GIT_ENABLED=1`, or `ASTER_TEAM_POLICY_FILE` opts into per-request UUID/group reads; default off. Requires an OIDC signed UUID claim, HTTPS API origin and a dedicated Aster read token. Shared-model authority additionally needs stable admin/editor group UUIDs. Team-policy registration needs no GitHub credentials. Live removal/read-after-write proof is deployment-specific. | `crates/server/src/current_identity.rs` fake API tests; `crates/server/src/authentik-catalog-team.feature` startup test; [isolated real Authentik revocation proof](plans/odcs-ai-catalog-rv.md); `crates/server/src/shared-model-authority.feature` |
| Engine grants | `Grants` (`crates/core/src/grants.rs`) | `postgres`, `memory` | `providers::metadata` on `ASTER_METADATA_STORE` | `crates/core/features/authorization.feature` |
| Audit sink | `AuditSink` (`crates/core/src/audit.rs`) | `postgres`, `memory` | `providers::metadata` on `ASTER_METADATA_STORE` | `crates/server/src/audit-persistence.feature` |
| LLM endpoint store | `LlmStore` (`crates/core/src/llm.rs`) | `postgres`, `memory` | `providers::metadata` on `ASTER_METADATA_STORE` | `crates/server/src/personal-helper-registration.feature`, `crates/server/src/personal-helper-use.feature` |
| Skill registry and personal defaults | `SkillStore` (`crates/core/src/skills.rs`) | `postgres`, `memory` | `providers::metadata` on `ASTER_METADATA_STORE` | `crates/server/src/skill-selection.feature` |
| Personal model capability | `PersonalModelPolicyStore` (`crates/core/src/personal_model_policy.rs`) | `postgres`, `memory` | `providers::metadata` on `ASTER_METADATA_STORE`; default deny | `crates/server/src/personal-model-permissions.feature` |
| Shared model store | `SharedModelStore` (`crates/core/src/shared_models.rs`) | `postgres`, `memory` | `providers::metadata` on `ASTER_METADATA_STORE`; administrator routes additionally require `ASTER_SHARED_MODELS_ENABLED=1`, an approved HTTPS origin and a versioned application key | `crates/server/src/shared-model-use.feature`, `crates/server/src/company-model-access.feature` |
| Sessions | `SessionRegistry` (`crates/core/src/state.rs`) | `valkey`, `memory` | `providers::state` on `ASTER_STATE_STORE` | `crates/core/src/session-state.feature` |
| OIDC handshakes | `HandshakeStore` (`crates/core/src/state.rs`) | `valkey`, `memory` | `providers::state` on `ASTER_STATE_STORE` | `crates/core/src/session-state.feature` |
| Workspace hosting | `WorkspaceHosting` (`crates/core/src/workspace.rs`) | GitHub App, scoped fake API in tests | `providers::workspace_hosting`, `ASTER_WORKSPACE_HOSTING=github-app` | `crates/server/src/workspace-repositories.feature`, `crates/server/src/pull-request-retry.feature` |
| Workspace checkout | `WorkspaceCheckout`, `WorkspaceCheckouts` (`crates/core/src/workspace.rs`) | Git CLI, temporary Git fixture | `providers::workspace_checkouts`, `ASTER_WORKSPACE_CHECKOUTS=git` | `crates/core/src/workspace-checkout.feature`, `crates/server/src/shallow-checkout.feature` |
| Workspace recovery | `WorkspaceRecovery` (`crates/core/src/workspace.rs`) | `s3`, object-store memory fixture in tests | `providers::workspace_recovery`; explicit HTTPS endpoint, bucket, region and secret-store credentials; opt-in `ASTER_WORKSPACES_ENABLED=1` | `crates/server/src/workspace-checkpoints.feature` |
| Working state | `UserState` (`crates/core/src/state.rs`) | `valkey`, `memory` | `providers::state` on `ASTER_STATE_STORE` | `crates/core/features/working-state.feature` |
| Semantic format | `SemanticFormat` (`crates/core/src/semantic.rs`) | `cube` (semantic layer), `odcs` (data contract) | `semantic::format` on the `target` a render request names | `crates/core/features/semantic-models.feature` |

Store, engine and catalog providers need an implementation plus one arm in
their selection function (`crates/engines/src/lib.rs`,
`crates/catalogs/src/lib.rs`, or `crates/server/src/providers.rs`).

Catalog `secret://KEY` references pass through `catalog_from_config_with_secrets`
before the same central kind registry. The server supplies its selected
`SecretStore`; the controller supplies `EnvSecrets` for its environment-based
configuration. The bound S6 fixture is `crates/server/features/odcs-s6-bound.feature`.
There is no additional secret provider or live-target activation.

Native Trino uses `information_schema` through `/v1/statement`, with `X-Trino-User:
aster` and optional resolved bearer `token`; OAuth `credential` is unsupported.
Each metadata operation shares a 10-second deadline, 4 MiB response budget and
64-request ceiling, plus 10,000 metadata rows. Exceeding a ceiling or receiving
incomplete/error metadata fails the entire observation. Continuations must retain
the configured origin; redirects are disabled. Native table descriptors prove
registration, not row-read authorization. Caller-budgeted AI schema observation
remains unavailable. Separate IDs `tpch` and `tpcds` can select their respective
native aliases at the same Trino endpoint; no benchmark table list is hard-coded.

## Deliberately not abstracted

Each row names what would force the abstraction, so the decision is on record
instead of implicit.

| Domain | Today | Abstract when |
|---|---|---|
| Metadata DB internals for the controller | the controller issues its two statements directly (`crates/controller/src/main.rs`) | a second metadata database must be supported |
| Clock | `aster-core` ports already take `now`; the server layer calls `SystemTime::now()` | a server-level scenario must freeze time |
| Telemetry | process-wide `tracing` subscriber, chosen in each binary | a second exporter or sink is required |
| Migration runner | idempotent `migrations/*.sql` applied with `sqlx::raw_sql` at boot | the schema starts evolving (move to `sqlx::migrate!`) |
| Notebook text format | one `.aster` format (D8); `to_text`/`from_text` in `crates/core/src/notebook.rs` | a second notebook format must round-trip |
| HTTP client | one client per component (engines, catalogs, server, OIDC) | providers need different transport policy (proxies, per-host limits) |
| Role parsing | three call sites (core serde, server `parse_role`, OIDC mapping) | a role is added — collapse into one `FromStr` first |
| Non-secret configuration | environment via `AppConfig::from_env` | values must come from a file or an API |


## Notebook conversation memory

`ConversationStore` owns private per-user/per-notebook transcripts. Each scope
(notebook or notebook+cell) holds zero or more sessions keyed by a server-owned
session id; listing is newest first. Pending MCP turns use atomic revision
transitions in the same store, including confirmation and interrupted-operation
state. Exact-session deletion checks owner, scope and revision atomically and
refuses pending tool turns. PostgreSQL removes the legacy source row in the
same transaction, serialized with bootstrap so history cannot be reimported.
Implementations:
`InMemoryConversations` and `PgConversations`, selected by
`providers::conversations`. The default `metadata` reuses the metadata provider's
store/pool; `postgres` uses `ASTER_CONVERSATION_DATABASE_URL` and installs only
conversation tables; `memory` is disposable. Setting the secondary URL selects
PostgreSQL unless `ASTER_CONVERSATION_STORE` explicitly overrides it.
Unknown providers and missing dedicated URLs fail startup. PostgreSQL installs
`conversation_sessions` and backfills the earlier single-conversation rows as
their first session (phrase from the first user message, original timestamp).

Contract: `crates/server/features/notebook-sessions.feature` and the browser
checks in `crates/server/assets/conversation-controls.feature`.

## Notebook session exchange

`ExchangeStore` owns the notebook session's ephemeral view of cell material: one
summary per notebook and each cell's last recorded result. Implementations:
`InMemoryExchanges` and `PgExchanges`, selected by `providers::exchanges`.
Setting `ASTER_EXCHANGE_DATABASE_URL` selects `postgres`, which installs only
exchange tables and never touches the notebook documents; `ASTER_EXCHANGE_STORE`
overrides that selection explicitly, and `memory` is disposable and is the
default, so an unset URL never writes exchange rows into the metadata store.
Unknown providers and missing dedicated URLs fail startup. At most 100 rows are
kept per cell and a summary is limited to 8 KiB.

Contract: `crates/server/features/notebook-session-exchange.feature`.
Results and summaries are bookkeeping, not documents: clearing the store loses
them and never touches a notebook or a stored conversation.

Terraform-managed profiles have no MCP registry. Both Admin and User follow [managed MCP](../crates/server/src/managed-mcp.feature). The registration and transport providers below apply only to legacy configuration.

`McpStore`: metadata provider (`memory` → `InMemoryMcp`, `postgres` → `PgMcp`), selected in `providers::metadata`; encrypted registrations and revisioned access metadata. Contract: `crates/server/src/mcp-access.feature` and `crates/server/src/mcp-demo.feature`.

`McpTransport`: `http` → `HttpMcp`, selected in `providers::mcp_transport`; tests use disposable loopback HTTP fixtures. Contract: `crates/server/src/mcp-access.feature` and `crates/server/src/mcp-demo.feature`.

`McpCallGuard`: in-process current-identity/revision policy (`CurrentCall`); no configurable external provider. Checked immediately before HTTP tool dispatch.

Notebook Git history uses the existing `NotebookStore` port: bounded revision listing and exact revision reads. Restore reuses conditional saves and owner revision updates; no separate checkpoint provider is introduced.
