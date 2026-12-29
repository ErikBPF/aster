//! The aster server: the HTTP/HTML surface, the multiprotocol RPC surface, the
//! git-backed notebook store and the shared-state adapters.
//!
//! `main.rs` is only the composition entry point; everything testable lives
//! here so integration tests can build a state with in-memory stores and drive
//! the router in process.

use std::io::Read as _;
use std::sync::Arc;
use std::time::Instant;

use aster_core::{
    authorize, authorize_engine, AppConfig, AuditEvent, AuditSink, CatalogId, CatalogRegistry,
    CoreError, DataContract, EngineId, EngineRegistry, Grants, HandshakeStore, Health,
    IdentityProvider, LlmStore, Notebook, NotebookOwnerChange, NotebookOwners,
    NotebookPrecondition, NotebookSave, NotebookSnapshot, NotebookStore, Principal, QueryRequest,
    Role, SecretStore, SessionRegistry, UserState, WorkingState,
};

mod access;
mod ai;
mod ai_context;
mod api;
mod catalog_analysis;
pub mod catalog_assets;
mod catalog_inventory;
mod contract_reads;
mod contracts;
mod conversations;
mod current_identity;
mod exchange;
mod github_app;
mod gitstore;
mod identity;
pub mod mcp;
mod mcp_http;
pub mod mcp_pg;
mod notebook_tools;
mod notebook_workspaces;
pub mod odcs_intake;
pub mod personal_models;
pub mod personal_models_pg;
mod providers;
mod shared_models;
mod shared_models_pg;
pub mod skills;
pub mod skills_pg;
mod state;
mod store;
mod team_git;
mod telemetry;
mod web;
pub mod workspace;
#[cfg(test)]
mod workspace_boot_tests;
mod workspace_recovery;
mod workspace_snapshot;

use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
    Json, Router,
};
use identity::OidcConfig;
use serde::{Deserialize, Serialize};
use tower_http::trace::{DefaultOnResponse, TraceLayer};
use tracing::Level;

/// Also exported for integration tests, which build a state with a temporary
/// checkout.
pub use gitstore::{GitNotebookStore, NotebookWorkspaceBinding};
pub use mcp_http::HttpMcp;
pub use notebook_workspaces::{TeamPolicy, TeamTarget, TeamWorkspaces};
pub use shared_models::{DestinationPolicy, Keyring, SharedModels};
pub use team_git::{TeamGitPolicy, TeamGitTargetView, TeamGitTargets, TeamGitVerifier};
pub use telemetry::{metrics_router, Metrics};

/// Everything a request needs. Public so integration tests can build one with
/// in-memory stores and a stub engine.
pub struct AppState {
    pub config: AppConfig,
    pub access: Option<Arc<aster_core::AccessPolicy>>,
    pub engines: EngineRegistry,
    pub catalogs: CatalogRegistry,
    /// Optional local Git checkout for catalog Markdown and images.
    pub catalog_assets: Option<Arc<crate::catalog_assets::CatalogAssets>>,
    pub grants: Arc<dyn Grants>,
    pub audit: Arc<dyn AuditSink>,
    pub notebooks: Arc<dyn NotebookStore>,
    pub notebook_owners: Arc<dyn NotebookOwners>,
    pub notebook_write: Arc<tokio::sync::Mutex<()>>,
    /// Opt-in team workspaces; absent during the V2a legacy migration.
    pub team_workspaces: Option<Arc<TeamWorkspaces>>,
    pub durable_workspaces: Option<Arc<workspace::Workspaces>>,
    /// Verified team destination metadata. No workspace or Sync activation yet.
    pub team_git_targets: Option<Arc<TeamGitTargets>>,
    pub skills: Arc<dyn aster_core::skills::SkillStore>,
    pub mcp: Option<Arc<crate::mcp::McpRegistry>>,
    pub personal_model_policy: Arc<dyn aster_core::PersonalModelPolicyStore>,
    pub personal_model_destinations: Option<DestinationPolicy>,
    pub personal_models_enabled: bool,
    pub llm: Arc<dyn LlmStore>,
    /// Disabled until the administrator supplies an approved destination and
    /// versioned encryption key. Shared use is a later authorization slice.
    pub shared_models: Option<Arc<SharedModels>>,
    /// Live current membership authority for shared-model use and management.
    /// Absent unless the explicit production opt-in is fully configured.
    pub current_identity: Option<Arc<dyn aster_core::CurrentIdentityProvider>>,
    /// Separate ordinary-use switch; administrators can pre-register and grant
    /// with fresh authority while this remains false.
    pub shared_model_use_enabled: bool,
    pub conversations: Arc<dyn aster_core::ConversationStore>,
    /// The notebook session exchange: one summary and each cell's last result.
    pub exchanges: Arc<dyn aster_core::ExchangeStore>,
    /// Contract files, read once at startup; deployment artifacts, not user data.
    pub contracts: Arc<Vec<DataContract>>,
    /// Internal preserved artifacts; never serialized as legacy contract responses.
    pub compiled_contracts: Option<Arc<odcs_intake::CompiledBundle>>,
    pub http: reqwest::Client,
    pub sessions: Arc<dyn SessionRegistry>,
    /// OIDC handshake payloads, redeemed once per login (D20).
    pub handshakes: Arc<dyn HandshakeStore>,
    /// Idle timeout of a session, echoed as the session cookie's Max-Age.
    pub session_ttl_seconds: i64,
    /// Where each subject left off, shared across containers (D18).
    pub user_state: Arc<dyn UserState>,
    /// Secret resolution: environment today, Vault/OpenBao or a file next.
    pub secrets: Arc<dyn SecretStore>,
    /// The identity provider, when one is configured.
    pub identity: Option<Arc<dyn IdentityProvider>>,
    /// Accepts the pre-SSO header/cookie identity seam. Off whenever an
    /// identity provider is configured, unless explicitly forced for local
    /// development.
    pub dev_login: bool,
    /// Request counters and latency, rendered by the metrics listener.
    pub metrics: Arc<Metrics>,
}

async fn build_state(config: AppConfig) -> anyhow::Result<Arc<AppState>> {
    config.validate_catalog_bindings()?;
    let access = access::load(&config).await?;
    if std::env::var("ASTER_ALLOW_PROTECTED_METADATA").as_deref() == Ok("1")
        && std::env::var("ASTER_SIM_MODE").as_deref() != Ok("1")
    {
        anyhow::bail!(
            "ASTER_ALLOW_PROTECTED_METADATA requires ASTER_SIM_MODE=1; it is a simulation-only metadata policy"
        );
    }
    let mut engines = EngineRegistry::new();
    for engine_config in &config.engines {
        engines.register(aster_engines::engine_from_config(engine_config)?);
    }

    // Catalog credentials use the same selected store as the other server secrets.
    let secrets = providers::secret_store(&providers::kind("ASTER_SECRET_STORE", "env"))?;
    let mut catalogs = CatalogRegistry::new();
    for catalog_config in &config.catalogs {
        catalogs.register(
            aster_catalogs::catalog_from_config_with_secrets(catalog_config, &*secrets).await?,
        );
    }

    let seeds = if access.is_some() {
        Vec::new()
    } else {
        parse_grants(&std::env::var("ASTER_GRANTS").unwrap_or_default())
    };

    // Where a secret lives is a provider decision; the process asks for a key.
    let database_url = secrets.get("DATABASE_URL").await?;
    let state_url = secrets.get("ASTER_STATE_URL").await?;

    let metadata_kind = providers::kind(
        "ASTER_METADATA_STORE",
        if database_url.is_some() {
            "postgres"
        } else {
            "memory"
        },
    );
    let personal_keys = match secrets.get("ASTER_PERSONAL_MODEL_KEYS").await? {
        Some(keys) => Some(Keyring::parse(
            &std::env::var("ASTER_PERSONAL_MODEL_ACTIVE_KEY")?,
            &keys,
        )?),
        None => None,
    };
    let personal_models_enabled = metadata_kind == "memory" || personal_keys.is_some();
    let mut personal_model_destinations = if access.is_some() {
        None
    } else {
        Some(DestinationPolicy::parse(
            &std::env::var("ASTER_PERSONAL_MODEL_ALLOWED_ORIGINS").unwrap_or_default(),
        )?)
    };
    let metadata = providers::metadata(
        &metadata_kind,
        database_url.as_deref(),
        &seeds,
        personal_keys,
    )
    .await?;

    if access.is_some() {
        anyhow::ensure!(
            [
                "ASTER_SHARED_MODELS_ENABLED",
                "ASTER_SHARED_MODEL_AUTHORITY_ENABLED",
                "ASTER_SHARED_MODEL_USE_ENABLED"
            ]
            .iter()
            .all(|key| std::env::var_os(key).is_none_or(|value| value == "0")),
            "managed access policy cannot use the legacy shared-model registry"
        );
    }
    let shared_models = match std::env::var("ASTER_SHARED_MODELS_ENABLED")
        .unwrap_or_else(|_| "0".into())
        .as_str()
    {
        "0" => None,
        "1" => {
            let active = std::env::var("ASTER_SHARED_MODEL_ACTIVE_KEY")?;
            let keyset = aster_core::require(&*secrets, "ASTER_SHARED_MODEL_KEYS").await?;
            let origins = std::env::var("ASTER_SHARED_MODEL_ALLOWED_ORIGINS").unwrap_or_default();
            let registry = SharedModels::new(
                metadata.shared_models.clone(),
                DestinationPolicy::parse(&origins)?,
                Keyring::parse(&active, &keyset)?,
            );
            registry.verify_keys().await?;
            Some(Arc::new(registry))
        }
        _ => anyhow::bail!("ASTER_SHARED_MODELS_ENABLED must be 0 or 1"),
    };

    let conversation_url = secrets.get("ASTER_CONVERSATION_DATABASE_URL").await?;
    let conversation_store = providers::conversations(
        &providers::kind(
            "ASTER_CONVERSATION_STORE",
            if conversation_url.is_some() {
                "postgres"
            } else {
                "metadata"
            },
        ),
        conversation_url.as_deref(),
        metadata.conversations.clone(),
    )
    .await?;
    let exchange_url = secrets.get("ASTER_EXCHANGE_DATABASE_URL").await?;
    let exchange_store = providers::exchanges(
        &providers::kind(
            "ASTER_EXCHANGE_STORE",
            if exchange_url.is_some() {
                "postgres"
            } else {
                "memory"
            },
        ),
        exchange_url.as_deref(),
    )
    .await?;

    let notebook_dir =
        std::env::var("ASTER_NOTEBOOK_DIR").unwrap_or_else(|_| "data/notebooks".into());
    let notebook_branch =
        std::env::var("ASTER_NOTEBOOK_BRANCH").unwrap_or_else(|_| "session".into());
    let notebooks = providers::notebooks(
        &providers::kind("ASTER_NOTEBOOK_STORE", "git"),
        notebook_dir.clone(),
        notebook_branch,
    )?;

    // Sessions are opaque ids resolved in a shared store (D20), so a session
    // created by one container is accepted by the next and survives a restart.
    let session_ttl = env_seconds("ASTER_SESSION_TTL_SECONDS", 28_800);
    let handshake_ttl = env_seconds("ASTER_HANDSHAKE_TTL_SECONDS", 300);
    let user_ttl = env_seconds("ASTER_USER_STATE_TTL_SECONDS", 2_592_000);
    let state_kind = providers::kind(
        "ASTER_STATE_STORE",
        if state_url.is_some() {
            "valkey"
        } else {
            "memory"
        },
    );
    let stores = providers::state(
        &state_kind,
        state_url.as_deref(),
        session_ttl,
        handshake_ttl,
        user_ttl,
    )
    .await?;
    tracing::info!(metadata = %metadata_kind, state = %state_kind, "providers selected");

    let compiled_contracts = tokio::task::spawn_blocking(odcs_intake::from_env).await??;
    // Compiled intake is internal until S3 supplies whole-contract admission.
    let contracts = if compiled_contracts.is_some() {
        Vec::new()
    } else {
        let contract_dir =
            std::env::var("ASTER_CONTRACTS_DIR").unwrap_or_else(|_| "contracts".into());
        tokio::task::spawn_blocking(move || contracts::load(std::path::Path::new(&contract_dir)))
            .await?
    };

    let identity_kind = providers::kind(
        "ASTER_IDP_KIND",
        if std::env::var("ASTER_OIDC_ISSUER").is_ok() {
            "oidc"
        } else {
            "none"
        },
    );
    let identity = providers::identity(&identity_kind, OidcConfig::from_env(&*secrets).await)?;
    let dev_login = identity.is_none() || std::env::var("ASTER_DEV_LOGIN").is_ok();
    match std::env::var("ASTER_MOCK_ASSISTANT").as_deref() {
        Ok("1") => {
            personal_model_destinations = Some(
                personal_model_destinations
                    .take()
                    .expect("configured policy")
                    .with_mock_assistant(identity.is_none() && dev_login)?,
            );
        }
        Ok("0") | Err(_) => {}
        _ => anyhow::bail!("ASTER_MOCK_ASSISTANT must be 0 or 1"),
    }
    tracing::info!(identity = %identity_kind, "identity provider selected");
    if identity.is_none() {
        tracing::warn!("ASTER_OIDC_ISSUER unset; using the header/cookie dev identity seam");
    } else if dev_login {
        tracing::warn!("ASTER_DEV_LOGIN set; the dev identity seam is accepted alongside SSO");
    }

    anyhow::ensure!(
        access.is_none() || !dev_login,
        "managed access policy requires verified OIDC without development login"
    );
    let mcp_keys = if access.is_none() {
        secrets.get("ASTER_MCP_KEYS").await?
    } else {
        None
    };
    let mcp = match mcp_keys {
        Some(keyset) => {
            let active = std::env::var("ASTER_MCP_ACTIVE_KEY")?;
            let mut registry = crate::mcp::McpRegistry::new(
                metadata.mcp.clone(),
                DestinationPolicy::parse(
                    &std::env::var("ASTER_MCP_ALLOWED_ORIGINS").unwrap_or_default(),
                )?,
                Keyring::parse(&active, &keyset)?,
                providers::mcp_transport(&providers::kind("ASTER_MCP_TRANSPORT", "http"))?,
            );
            if std::env::var("ASTER_MCP_DEMO").as_deref() == Ok("1") {
                if identity.is_some() || !dev_login {
                    anyhow::bail!("MCP demo requires isolated development identity");
                }
                registry = registry.with_development_endpoint(
                    std::env::var("ASTER_MCP_DEMO_ENDPOINT")
                        .unwrap_or_else(|_| "http://127.0.0.1:7777/mcp".into()),
                )?;
            }
            registry.verify_keys().await?;
            Some(Arc::new(registry))
        }
        None => None,
    };

    let authority_enabled = match std::env::var("ASTER_SHARED_MODEL_AUTHORITY_ENABLED")
        .unwrap_or_else(|_| "0".into())
        .as_str()
    {
        "0" => false,
        "1" => true,
        _ => anyhow::bail!("ASTER_SHARED_MODEL_AUTHORITY_ENABLED must be 0 or 1"),
    };
    let ai_authority_enabled = match std::env::var("ASTER_AI_AUTHORITY_ENABLED")
        .unwrap_or_else(|_| "0".into())
        .as_str()
    {
        "0" => false,
        "1" => true,
        _ => anyhow::bail!("ASTER_AI_AUTHORITY_ENABLED must be 0 or 1"),
    };
    let team_git_enabled = match std::env::var("ASTER_TEAM_GIT_ENABLED")
        .unwrap_or_else(|_| "0".into())
        .as_str()
    {
        "0" => false,
        "1" => true,
        _ => anyhow::bail!("ASTER_TEAM_GIT_ENABLED must be 0 or 1"),
    };
    let workspaces_enabled = match std::env::var("ASTER_WORKSPACES_ENABLED")
        .unwrap_or_else(|_| "0".into())
        .as_str()
    {
        "0" => false,
        "1" => true,
        _ => anyhow::bail!("ASTER_WORKSPACES_ENABLED must be 0 or 1"),
    };
    if workspaces_enabled && (!team_git_enabled || dev_login) {
        anyhow::bail!("durable workspaces require team Git and verified OIDC without dev login");
    }
    let team_policy_file = std::env::var("ASTER_TEAM_POLICY_FILE").ok();
    if team_policy_file.is_some() && team_git_enabled {
        anyhow::bail!("choose team policy or team Git registration, not both");
    }
    let shared_model_use_enabled = match std::env::var("ASTER_SHARED_MODEL_USE_ENABLED")
        .unwrap_or_else(|_| "0".into())
        .as_str()
    {
        "0" => false,
        "1" => true,
        _ => anyhow::bail!("ASTER_SHARED_MODEL_USE_ENABLED must be 0 or 1"),
    };
    if shared_model_use_enabled && !authority_enabled {
        anyhow::bail!("shared-model use requires current identity authority");
    }
    let current_identity: Option<Arc<dyn aster_core::CurrentIdentityProvider>> = match access
        .is_some()
        || authority_enabled
        || ai_authority_enabled
        || team_git_enabled
        || team_policy_file.is_some()
    {
        false => None,
        true => {
            if authority_enabled && shared_models.is_none() {
                anyhow::bail!("shared-model authority needs a registry");
            }
            if identity_kind != "oidc"
                || identity.is_none()
                || std::env::var("ASTER_IDP_USER_UUID_CLAIM")
                    .ok()
                    .is_none_or(|claim| claim.trim().is_empty())
            {
                anyhow::bail!(
                    "team Git/shared-model authority needs OIDC and a signed user UUID claim"
                );
            }
            let required = |name| {
                std::env::var(name)
                    .ok()
                    .filter(|value| !value.trim().is_empty())
                    .ok_or_else(|| anyhow::anyhow!("{name} is required for shared-model authority"))
            };
            let origin = required("ASTER_AUTHENTIK_API_ORIGIN")?;
            let token = aster_core::require(&*secrets, "ASTER_AUTHENTIK_READ_TOKEN").await?;
            let reader = if access.is_some() {
                current_identity::AuthentikCurrentIdentity::managed(
                    &origin,
                    token,
                    std::env::var("ASTER_AUTHENTIK_EDITOR_GROUP_UUID")
                        .ok()
                        .as_deref(),
                )?
            } else if authority_enabled || ai_authority_enabled || workspaces_enabled {
                let admin_group = required("ASTER_AUTHENTIK_ADMIN_GROUP_UUID")?;
                let editor_group = required("ASTER_AUTHENTIK_EDITOR_GROUP_UUID")?;
                current_identity::AuthentikCurrentIdentity::new(
                    &origin,
                    token,
                    &admin_group,
                    &editor_group,
                )?
            } else {
                current_identity::AuthentikCurrentIdentity::new_for_team_git(&origin, token)?
            };
            let reader = if let Ok(path) = std::env::var("ASTER_AUTHENTIK_CA_FILE") {
                let pem = tokio::task::spawn_blocking(move || {
                    odcs_intake::read_regular(std::path::Path::new(&path), 65536)
                })
                .await??;
                reader.with_ca(&pem)?
            } else {
                reader
            };
            Some(Arc::new(reader))
        }
    };

    let mut workspace_hosting = None;
    let team_git_targets = if team_git_enabled {
        if metadata_kind != "postgres" {
            anyhow::bail!("team Git requires PostgreSQL metadata storage");
        }
        let required = |name| {
            std::env::var(name)
                .ok()
                .filter(|value| !value.trim().is_empty())
                .ok_or_else(|| anyhow::anyhow!("{name} is required for team Git"))
        };
        let policy_file = required("ASTER_TEAM_GIT_POLICY_FILE")?;
        let mut bytes = Vec::new();
        std::fs::File::open(&policy_file)?
            .take(65_537)
            .read_to_end(&mut bytes)?;
        if bytes.len() > 65_536 {
            anyhow::bail!("team Git policy exceeds 64 KiB");
        }
        let policy: std::collections::HashMap<String, TeamGitPolicy> =
            serde_json::from_slice(&bytes)?;
        let app_id: u64 = required("ASTER_GITHUB_APP_ID")?.parse()?;
        let key_name = required("ASTER_GITHUB_APP_KEY_NAME")?;
        aster_core::require(&*secrets, &key_name).await?;
        let app = Arc::new(github_app::GithubApp::new(
            "https://api.github.com/",
            app_id,
            &key_name,
            secrets.clone(),
        )?);
        if workspaces_enabled {
            workspace_hosting = Some(providers::workspace_hosting(
                &providers::kind("ASTER_WORKSPACE_HOSTING", "github-app"),
                app.clone(),
            )?);
        }
        Some(Arc::new(
            TeamGitTargets::connect(
                database_url
                    .as_deref()
                    .ok_or_else(|| anyhow::anyhow!("team Git requires DATABASE_URL"))?,
                policy,
                app,
            )
            .await?,
        ))
    } else {
        None
    };

    let team_workspaces = if let Some(path) = team_policy_file {
        Some(Arc::new(
            tokio::task::spawn_blocking(move || -> anyhow::Result<_> {
                let bytes = odcs_intake::read_regular(std::path::Path::new(&path), 65_536)?;
                let policy: std::collections::HashMap<String, notebook_workspaces::TeamPolicy> =
                    serde_json::from_slice(&bytes)?;
                if policy.is_empty()
                    || policy.values().any(|rule| {
                        current_identity::uuid(&rule.member_claim).as_deref()
                            != Some(rule.member_claim.as_str())
                            || current_identity::uuid(&rule.maintainer_claim).as_deref()
                                != Some(rule.maintainer_claim.as_str())
                            || rule.member_claim == rule.maintainer_claim
                    })
                {
                    anyhow::bail!("team policy requires distinct stable Authentik group UUIDs");
                }
                Ok(TeamWorkspaces::new(
                    std::path::Path::new(&notebook_dir).join(".aster-teams"),
                    policy,
                )?)
            })
            .await??,
        ))
    } else {
        None
    };
    let durable_workspaces = if workspaces_enabled {
        let required = |name| {
            std::env::var(name)
                .ok()
                .filter(|value| !value.trim().is_empty())
                .ok_or_else(|| anyhow::anyhow!("{name} is required for durable workspaces"))
        };
        let recovery = providers::workspace_recovery(
            &providers::kind("ASTER_WORKSPACE_RECOVERY", "s3"),
            &required("ASTER_WORKSPACE_S3_ENDPOINT")?,
            &required("ASTER_WORKSPACE_S3_BUCKET")?,
            &required("ASTER_WORKSPACE_S3_REGION")?,
            &*secrets,
        )
        .await?;
        let service = Arc::new(
            workspace::Workspaces::connect(
                database_url
                    .as_deref()
                    .ok_or_else(|| anyhow::anyhow!("durable workspaces require DATABASE_URL"))?,
            )
            .await?
            .with_recovery(recovery)
            .with_checkout_provider(providers::workspace_checkouts(&providers::kind(
                "ASTER_WORKSPACE_CHECKOUTS",
                "git",
            ))?)
            .with_git(
                team_git_targets
                    .clone()
                    .ok_or_else(|| anyhow::anyhow!("durable workspaces require team Git"))?,
                workspace_hosting
                    .ok_or_else(|| anyhow::anyhow!("durable workspaces require hosting"))?,
            ),
        );
        service.start_maintenance();
        Some(service)
    } else {
        None
    };
    let metrics = Arc::new(Metrics::new());
    let catalog_assets = crate::catalog_assets::CatalogAssets::from_env()?.map(Arc::new);
    Ok(Arc::new(AppState {
        access,
        config,
        engines,
        catalogs,
        catalog_assets,
        grants: metadata.grants,
        audit: metadata.audit,
        notebooks,
        notebook_owners: metadata.notebook_owners,
        notebook_write: Arc::new(tokio::sync::Mutex::new(())),
        team_workspaces,
        durable_workspaces,
        team_git_targets,
        skills: metadata.skills,
        mcp,
        personal_model_policy: metadata.personal_model_policy,
        personal_model_destinations,
        personal_models_enabled,
        llm: metadata.llm,
        shared_models,
        current_identity,
        shared_model_use_enabled,
        conversations: conversation_store,
        exchanges: exchange_store,
        contracts: Arc::new(contracts),
        compiled_contracts: compiled_contracts.map(Arc::new),
        http: ai::outbound_http_client()?,
        sessions: stores.sessions,
        handshakes: stores.handshakes,
        session_ttl_seconds: session_ttl,
        user_state: stores.user_state,
        secrets,
        identity,
        dev_login,
        metrics,
    }))
}

#[cfg(test)]
mod team_git_boot_tests {
    use super::*;

    #[tokio::test]
    #[ignore = "requires disposable PostgreSQL; run this test alone"]
    async fn benchmark_local_notebooks_survive_postgres_and_git_reopen() {
        let root = tempfile::tempdir().unwrap();
        // This ignored test runs alone in a disposable database process.
        unsafe {
            std::env::set_var(
                "DATABASE_URL",
                std::env::var("ASTER_TEST_METADATA_URL").unwrap(),
            );
            std::env::set_var("ASTER_METADATA_STORE", "postgres");
            std::env::set_var("ASTER_STATE_STORE", "memory");
            std::env::set_var("ASTER_NOTEBOOK_MODE", "local");
            std::env::set_var("ASTER_NOTEBOOK_DIR", root.path());
        }
        let config = AppConfig {
            bind: String::new(),
            base_path: String::new(),
            engines: vec![],
            catalogs: vec![],
            catalog_bindings: vec![],
            default_engine: None,
            default_catalog: None,
        };
        let state = build_state(config.clone()).await.unwrap();
        let document: Notebook = serde_json::from_value(serde_json::json!({
            "id":"benchmark", "title":"Persistent", "cells":[{"id":"c1", "sql":"SELECT count(*) FROM nation",
            "engine":null,"metadata":{"catalog_context":"tpch","schema":"tiny"}}]
        })).unwrap();
        let saved = state
            .save_notebook_owned(&document, "alice", NotebookPrecondition::Absent)
            .await
            .unwrap();
        drop(state);
        let reopened = build_state(config).await.unwrap();
        let snapshot = reopened
            .owned_notebook_snapshot("benchmark", "alice")
            .await
            .unwrap();
        assert_eq!(snapshot.content_revision, saved.content_revision);
        assert_eq!(
            serde_json::to_value(&snapshot.notebook).unwrap(),
            serde_json::to_value(&document).unwrap()
        );
        assert_eq!(
            reopened.owned_notebooks("alice").await.unwrap(),
            vec!["benchmark"]
        );
        assert!(reopened.owned_notebooks("bob").await.unwrap().is_empty());
        assert!(matches!(
            reopened.owned_notebook_snapshot("benchmark", "bob").await,
            Err(CoreError::Unauthorized(_))
        ));
        assert!(matches!(
            reopened
                .save_notebook_owned(
                    &document,
                    "bob",
                    NotebookPrecondition::Blob(saved.content_revision)
                )
                .await,
            Err(CoreError::Unauthorized(_))
        ));
    }

    #[tokio::test]
    async fn authentik_catalog_team_boot_without_github_or_shared_models() {
        if std::env::var_os("ASTER_TEAM_BOOT_CHILD").is_none() {
            let root = tempfile::tempdir().unwrap();
            let policy = root.path().join("teams.json");
            std::fs::write(&policy, r#"{"aster-editors":{"member_claim":"aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa","maintainer_claim":"bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb","allowed_repositories":["ErikBPF/aster"]}}"#).unwrap();
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "team_git_boot_tests::authentik_catalog_team_boot_without_github_or_shared_models", "--nocapture"])
                .env("ASTER_TEAM_BOOT_CHILD", "1")
                .env("ASTER_NOTEBOOK_MODE", "local")
                .env("ASTER_TEAM_POLICY_FILE", &policy)
                .env("ASTER_NOTEBOOK_DIR", root.path().join("notebooks"))
                .env("ASTER_METADATA_STORE", "memory")
                .env("ASTER_STATE_STORE", "memory")
                .env("ASTER_TEAM_GIT_ENABLED", "0")
                .env("ASTER_SHARED_MODELS_ENABLED", "0")
                .env("ASTER_SHARED_MODEL_AUTHORITY_ENABLED", "0")
                .env("ASTER_SHARED_MODEL_USE_ENABLED", "0")
                .env("ASTER_OIDC_ISSUER", "https://id.example.invalid/application/o/aster/")
                .env("ASTER_IDP_KIND", "oidc")
                .env("ASTER_IDP_USER_UUID_CLAIM", "aster_user_uuid")
                .env("ASTER_AUTHENTIK_API_ORIGIN", "https://id.example.invalid/")
                .env("ASTER_AUTHENTIK_READ_TOKEN", "disposable-test-token")
                .env_remove("ASTER_GITHUB_APP_ID")
                .env_remove("ASTER_GITHUB_APP_KEY_NAME")
                .output().unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
        let state = build_state(AppConfig {
            bind: String::new(),
            base_path: String::new(),
            engines: vec![],
            catalogs: vec![],
            catalog_bindings: vec![],
            default_engine: None,
            default_catalog: None,
        })
        .await
        .unwrap();
        assert!(
            state.current_identity.is_some(),
            "fresh Authentik identity required"
        );
        let teams = state
            .team_workspaces
            .as_ref()
            .expect("registered catalog teams");
        let mut principal = aster_core::Principal {
            subject: "alice".into(),
            roles: vec![aster_core::Role::Viewer],
            groups: vec!["aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa".into()],
            user_uuid: Some("cccccccc-cccc-4ccc-8ccc-cccccccccccc".into()),
            display_name: None,
        };
        assert!(teams.member("aster-editors", &principal).is_ok());
        principal.groups.clear();
        assert!(teams.member("aster-editors", &principal).is_err());
        assert!(state.team_git_targets.is_none());
        assert!(state.shared_models.is_none());
        assert!(state.local_notebooks_enabled());
    }

    #[tokio::test]
    #[ignore = "requires disposable PostgreSQL from notebook-team-target-postgres.sh"]
    async fn team_only_boot_needs_no_shared_model_registry_or_role_groups() {
        let root = tempfile::tempdir().unwrap();
        let policy_path = root.path().join("teams.json");
        std::fs::write(
            &policy_path,
            r#"{"alpha":{"member_group_uuid":"aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa","maintainer_group_uuid":"bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb","installation_id":41,"allowed_repositories":{"example/alpha":73}}}"#,
        )
        .unwrap();
        // This filtered test runs alone in the disposable PostgreSQL runner.
        unsafe {
            std::env::set_var(
                "DATABASE_URL",
                std::env::var("ASTER_TEST_METADATA_URL").unwrap(),
            );
            std::env::set_var("ASTER_TEAM_GIT_ENABLED", "1");
            std::env::set_var("ASTER_TEAM_GIT_POLICY_FILE", &policy_path);
            std::env::set_var(
                "ASTER_OIDC_ISSUER",
                "https://id.example.invalid/application/o/aster/",
            );
            std::env::set_var("ASTER_IDP_USER_UUID_CLAIM", "aster_user_uuid");
            std::env::set_var("ASTER_AUTHENTIK_API_ORIGIN", "https://id.example.invalid/");
            std::env::set_var("ASTER_AUTHENTIK_READ_TOKEN", "disposable-test-token");
            std::env::set_var("ASTER_GITHUB_APP_ID", "7");
            std::env::set_var("ASTER_GITHUB_APP_KEY_NAME", "ASTER_TEST_GITHUB_APP_KEY");
            std::env::set_var("ASTER_TEST_GITHUB_APP_KEY", "disposable-test-key");
            std::env::set_var("ASTER_NOTEBOOK_DIR", root.path().join("notebooks"));
            std::env::set_var("ASTER_SHARED_MODELS_ENABLED", "0");
            std::env::set_var("ASTER_SHARED_MODEL_AUTHORITY_ENABLED", "0");
            std::env::remove_var("ASTER_AUTHENTIK_ADMIN_GROUP_UUID");
            std::env::remove_var("ASTER_AUTHENTIK_EDITOR_GROUP_UUID");
        }
        let state = build_state(AppConfig {
            bind: String::new(),
            base_path: String::new(),
            engines: vec![],
            catalogs: vec![],
            catalog_bindings: vec![],
            default_engine: None,
            default_catalog: None,
        })
        .await
        .unwrap();
        assert!(state.team_git_targets.is_some());
        assert!(state.current_identity.is_some());
        assert!(state.shared_models.is_none());
    }
}

/// Seconds from the environment, falling back on anything unparseable or
/// non-positive: a negative TTL would cast to a gigantic expiry in the store.
fn env_seconds(name: &str, default: i64) -> i64 {
    std::env::var(name)
        .ok()
        .and_then(|value| value.parse().ok())
        .filter(|value| *value > 0)
        .unwrap_or(default)
}

/// Parse `subject:engine,subject:engine` dev seeding.
fn parse_grants(spec: &str) -> Vec<(String, String)> {
    spec.split(',')
        .filter_map(|entry| entry.trim().split_once(':'))
        .map(|(subject, engine)| (subject.trim().to_string(), engine.trim().to_string()))
        .filter(|(subject, engine)| !subject.is_empty() && !engine.is_empty())
        .collect()
}

#[derive(Debug)]
struct ApiError(CoreError);

impl From<CoreError> for ApiError {
    fn from(error: CoreError) -> Self {
        Self(error)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = match self.0 {
            CoreError::Unauthorized(_) => StatusCode::FORBIDDEN,
            CoreError::NotFound(_) => StatusCode::NOT_FOUND,
            CoreError::Invalid(_) | CoreError::Query(_) => StatusCode::BAD_REQUEST,
            CoreError::Conflict(_) => StatusCode::CONFLICT,
            _ => StatusCode::BAD_GATEWAY,
        };
        // 5xx details can carry git stderr or upstream internals: log them and
        // hand the client a generic message. A `Query` error is the engine
        // rejecting the statement, so its own wording is what the caller needs.
        let message = match &self.0 {
            CoreError::Unauthorized(message)
            | CoreError::NotFound(message)
            | CoreError::Conflict(message)
            | CoreError::Invalid(message)
            | CoreError::Query(message) => message.clone(),
            other => {
                tracing::error!(error = %other, "request failed");
                "upstream dependency failed".to_string()
            }
        };
        (status, Json(serde_json::json!({ "error": message }))).into_response()
    }
}

impl AppState {
    /// Contract team membership remains active when local notebooks are selected.
    pub(crate) fn local_notebooks_enabled(&self) -> bool {
        self.durable_workspaces.is_none()
            && (self.team_workspaces.is_none()
                || std::env::var("ASTER_NOTEBOOK_MODE").as_deref() == Ok("local"))
    }

    fn require_local_notebooks(&self) -> aster_core::Result<()> {
        if !self.local_notebooks_enabled() {
            return Err(CoreError::Unauthorized(
                "workspace-qualified notebook route required".into(),
            ));
        }
        Ok(())
    }

    pub(crate) async fn admit_notebook(&self, id: &str, actor: &str) -> aster_core::Result<()> {
        self.require_local_notebooks()?;
        if !aster_core::llm::valid_id(id) {
            return Err(CoreError::Invalid("invalid notebook id".into()));
        }
        let record = self
            .notebook_owners
            .record(&self.notebooks.source_key(), id)
            .await?;
        if record.as_ref().map(|record| record.owner.as_str()) != Some(actor) {
            return Err(CoreError::Unauthorized(
                "notebook is unassigned or owned by another user".into(),
            ));
        }
        Ok(())
    }

    pub(crate) async fn owned_notebook_snapshot(
        &self,
        id: &str,
        actor: &str,
    ) -> aster_core::Result<NotebookSnapshot> {
        let _read = self.notebook_write.lock().await;
        self.admit_notebook(id, actor).await?;
        self.notebook_snapshot(id).await
    }

    pub(crate) async fn owned_notebooks(&self, actor: &str) -> aster_core::Result<Vec<String>> {
        self.require_local_notebooks()?;
        let _read = self.notebook_write.lock().await;
        let mut owned = Vec::new();
        for id in self.notebooks.list(actor).await? {
            match self.admit_notebook(&id, actor).await {
                Ok(()) => owned.push(id),
                Err(CoreError::Unauthorized(_)) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(owned)
    }

    async fn notebook_snapshot(&self, id: &str) -> aster_core::Result<NotebookSnapshot> {
        self.notebooks.snapshot(id).await
    }

    pub(crate) async fn save_notebook_owned(
        &self,
        notebook: &Notebook,
        actor: &str,
        expected: NotebookPrecondition,
    ) -> aster_core::Result<NotebookSave> {
        self.save_notebook_owned_context(notebook, actor, expected, true)
            .await
    }

    pub(crate) async fn save_notebook_owned_context(
        &self,
        notebook: &Notebook,
        actor: &str,
        expected: NotebookPrecondition,
        preserve_omitted_context: bool,
    ) -> aster_core::Result<NotebookSave> {
        self.require_local_notebooks()?;
        let mut notebook = notebook.clone();
        let _write = self.notebook_write.lock().await;
        if matches!(expected, NotebookPrecondition::Blob(_)) {
            self.admit_notebook(&notebook.id, actor).await?;
        }
        let source = self.notebooks.source_key();
        let record = self.notebook_owners.record(&source, &notebook.id).await?;
        match &expected {
            NotebookPrecondition::Absent if record.is_some() => {
                return Err(CoreError::Conflict(
                    "notebook owner already assigned".into(),
                ));
            }
            NotebookPrecondition::Blob(oid)
                if record
                    .as_ref()
                    .is_some_and(|record| record.content_revision != *oid) =>
            {
                return Err(CoreError::Conflict(
                    "notebook owner revision needs administrator recovery".into(),
                ));
            }
            _ => {}
        }
        if preserve_omitted_context
            && notebook.context.is_none()
            && matches!(expected, NotebookPrecondition::Blob(_))
        {
            notebook.context = self
                .notebooks
                .snapshot(&notebook.id)
                .await?
                .notebook
                .context;
        }
        let saved = self
            .notebooks
            .save_if(&notebook, actor, expected.clone())
            .await?;
        if matches!(expected, NotebookPrecondition::Absent) {
            // A failed claim leaves a committed but unassigned read-only file for
            // administrator recovery. The service lock prevents local races.
            self.notebook_owners
                .change(NotebookOwnerChange {
                    source: source.clone(),
                    id: notebook.id.clone(),
                    expected_owner: None,
                    owner: actor.to_string(),
                    source_blob: saved.content_revision.clone(),
                    actor: actor.to_string(),
                    reason: Some("initial create".into()),
                })
                .await?;
        } else if let NotebookPrecondition::Blob(before) = expected {
            self.notebook_owners
                .advance(
                    &source,
                    &notebook.id,
                    actor,
                    &before,
                    &saved.content_revision,
                )
                .await?;
        }
        Ok(saved)
    }

    async fn assign_notebook_owner(
        &self,
        id: &str,
        actor: &str,
        request: AssignNotebookOwner,
    ) -> aster_core::Result<()> {
        let valid_subject = |subject: &str| {
            !subject.is_empty()
                && subject.len() <= 256
                && subject.trim() == subject
                && !subject.chars().any(char::is_control)
        };
        if !valid_subject(&request.owner)
            || request
                .expected_owner
                .as_deref()
                .is_some_and(|owner| !valid_subject(owner))
        {
            return Err(CoreError::Invalid(
                "owner must be an exact canonical subject".into(),
            ));
        }
        if request
            .reason
            .as_ref()
            .is_some_and(|reason| reason.len() > 1024 || reason.chars().any(char::is_control))
        {
            return Err(CoreError::Invalid("invalid owner correction reason".into()));
        }
        if request.expected_owner.is_some()
            && request
                .reason
                .as_ref()
                .is_none_or(|reason| reason.trim().is_empty())
        {
            return Err(CoreError::Invalid("owner correction needs a reason".into()));
        }
        let _write = self.notebook_write.lock().await;
        let snapshot = self.notebook_snapshot(id).await?;
        if snapshot.content_revision != request.expected_content_revision {
            return Err(CoreError::Conflict("notebook content changed".into()));
        }
        self.notebook_owners
            .change(NotebookOwnerChange {
                source: self.notebooks.source_key(),
                id: id.to_string(),
                expected_owner: request.expected_owner,
                owner: request.owner,
                source_blob: snapshot.content_revision,
                actor: actor.to_string(),
                reason: request.reason,
            })
            .await
    }
}

#[derive(Deserialize)]
struct AssignNotebookOwner {
    owner: String,
    expected_content_revision: String,
    #[serde(default)]
    expected_owner: Option<String>,
    #[serde(default)]
    reason: Option<String>,
}

fn notebook_precondition(headers: &HeaderMap) -> aster_core::Result<NotebookPrecondition> {
    let matched = headers.get_all(header::IF_MATCH).iter().collect::<Vec<_>>();
    let absent = headers
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .collect::<Vec<_>>();
    if matched.len() + absent.len() != 1 {
        return Err(CoreError::Invalid(
            "one notebook precondition is required".into(),
        ));
    }
    if let Some(value) = absent.first() {
        return if value.as_bytes() == b"*" {
            Ok(NotebookPrecondition::Absent)
        } else {
            Err(CoreError::Invalid("If-None-Match must be *".into()))
        };
    }
    let value = matched[0]
        .to_str()
        .map_err(|_| CoreError::Invalid("invalid If-Match".into()))?;
    let oid = value
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'))
        .ok_or_else(|| CoreError::Invalid("If-Match needs a quoted blob OID".into()))?;
    if !matches!(oid.len(), 40 | 64) || !oid.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(CoreError::Invalid("invalid notebook blob OID".into()));
    }
    Ok(NotebookPrecondition::Blob(oid.to_string()))
}

#[derive(Serialize)]
struct EngineSummary {
    id: EngineId,
    kind: String,
    endpoint: String,
    routing_group: Option<String>,
    health: Health,
}

#[derive(Serialize)]
struct CatalogSummary {
    id: CatalogId,
    kind: String,
    health: Health,
}

#[derive(Clone, Default, Deserialize)]
pub(crate) struct QueryBody {
    // Set only by the admitted, server-generated table preview.
    #[serde(skip)]
    preview: bool,
    sql: String,
    engine: Option<String>,
    /// Browse catalog instance selected by the caller, distinct from SQL alias.
    catalog_context: Option<String>,
    catalog: Option<String>,
    schema: Option<String>,
    max_rows: Option<usize>,
    /// The notebook and cell this run belongs to. When both are set the server
    /// records the cell's last result for the notebook session exchange.
    notebook: Option<String>,
    cell: Option<String>,
}

/// Runs one query attempt for an already identified caller: role check, engine
/// resolution, engine grant, execution, and exactly one audit row. Both the REST
/// route and the RPC leg call this, so the trail is the same whichever protocol
/// the caller used — and a refusal is recorded too, with `ok: false`.
pub(crate) async fn execute_query(
    state: &AppState,
    principal: &Principal,
    verified_session: bool,
    engine_token: Option<&aster_core::EngineToken>,
    body: &QueryBody,
) -> Result<aster_core::QueryResult, CoreError> {
    let mut body = body.clone();
    let mut engine_id = body.engine.clone().map(EngineId::new);

    let started = Instant::now();
    let admitted = match &state.access {
        Some(policy) if policy.can_query(principal) => Ok(()),
        Some(_) => Err(CoreError::Unauthorized("compute access denied".into())),
        None => authorize(principal, aster_core::Action::RunQuery),
    };
    let outcome = match admitted {
        Ok(()) => {
            run_attempt(
                state,
                principal,
                verified_session,
                engine_token,
                &mut body,
                &mut engine_id,
            )
            .await
        }
        Err(error) => Err(error),
    };
    let latency_ms = started.elapsed().as_millis() as u64;

    let (ok, row_count) = match &outcome {
        Ok((result, _)) => (true, result.rows.len()),
        Err(_) => (false, 0),
    };
    let event = AuditEvent {
        subject: principal.subject.clone(),
        // A refusal before routing has no engine: name that in the trail instead
        // of dropping the attempt.
        engine: engine_id.unwrap_or_else(|| EngineId::new("(unrouted)")),
        catalog: match &outcome {
            Ok((_, context)) => Some(context.clone()),
            Err(_) => body
                .catalog_context
                .clone()
                .or_else(|| body.catalog.clone())
                .or_else(|| state.config.default_catalog.clone()),
        },
        schema: body.schema.clone(),
        sql: body.sql.clone(),
        latency_ms,
        row_count,
        ok,
    };
    if let Err(error) = state.audit.record(&event).await {
        tracing::error!(%error, "failed to record audit event");
    }

    outcome.map(|(result, _)| result)
}

async fn run_attempt(
    state: &AppState,
    principal: &Principal,
    verified_session: bool,
    engine_token: Option<&aster_core::EngineToken>,
    body: &mut QueryBody,
    engine_id: &mut Option<EngineId>,
) -> Result<(aster_core::QueryResult, String), CoreError> {
    if let Some(notebook) = body.notebook.as_deref() {
        let document = conversations::check_notebook(state, principal, notebook).await?;
        if let Some(cell_id) = body.cell.as_deref() {
            if let Some(cell) = document.cells.iter().find(|entry| entry.id == cell_id) {
                if cell.kind() == aster_core::CellKind::Markdown {
                    return Err(CoreError::Invalid(
                        "markdown cells do not execute queries".into(),
                    ));
                }
            }
        }
        if let Some(context) = document.context.as_ref() {
            if context.catalog_context.as_deref().is_none_or(str::is_empty) {
                return Err(CoreError::Invalid(
                    "select a notebook catalog before running".into(),
                ));
            }
            if body
                .catalog_context
                .as_ref()
                .is_some_and(|value| Some(value) != context.catalog_context.as_ref())
                || body
                    .schema
                    .as_ref()
                    .is_some_and(|value| Some(value) != context.schema.as_ref())
            {
                return Err(CoreError::Invalid(
                    "the notebook selects its data context; save the notebook before changing it"
                        .into(),
                ));
            }
            body.catalog_context = context.catalog_context.clone();
            body.schema = context.schema.clone();
        }
        if let Some(notebook_engine) = document.engine.as_ref() {
            if engine_id
                .as_ref()
                .is_some_and(|requested| requested != notebook_engine)
            {
                return Err(CoreError::Invalid(
                    "the notebook selects its engine; save the notebook before changing it".into(),
                ));
            }
            *engine_id = Some(notebook_engine.clone());
        }
    }
    if engine_id.is_none() {
        *engine_id = state.config.default_engine.clone().map(EngineId::new);
    }
    let engine_id = engine_id
        .as_ref()
        .ok_or_else(|| CoreError::Invalid("no engine selected and no default".into()))?;
    let engine = state.engines.get(engine_id).ok_or_else(|| {
        if state.access.is_some() {
            CoreError::Unauthorized("compute access denied".into())
        } else {
            CoreError::NotFound("unknown engine".into())
        }
    })?;
    let binding = if let Some(policy) = &state.access {
        // Unknown and forbidden targets must not disclose different inventory details.
        resolve_catalog_binding(state, engine_id, body)
            .ok()
            .filter(|binding| managed_compute(policy, principal, binding))
            .ok_or_else(|| CoreError::Unauthorized("compute access denied".into()))?
    } else {
        authorize_engine(state.grants.as_ref(), &principal.subject, engine_id).await?;
        resolve_catalog_binding(state, engine_id, body)?
    };
    if binding.policy == aster_core::BindingPolicy::Protected && !verified_session {
        return Err(CoreError::Unauthorized(
            "protected catalog requires a verified session".into(),
        ));
    }
    let request = QueryRequest {
        /* A cell usually ends with a statement terminator, which the engines
        reject; trim it so every route sends a single statement. */
        sql: body
            .sql
            .trim_end()
            .trim_end_matches(';')
            .trim_end()
            .to_string(),
        // Spark Connect has no per-request session catalog; its SQL must
        // remain qualified and its adapter must not receive this value.
        catalog: engine
            .uses_catalog()
            .then(|| binding.native_catalog.clone()),
        schema: body.schema.clone(),
        max_rows: body.max_rows,
    };
    let identity = (binding.policy == aster_core::BindingPolicy::Protected).then(|| {
        aster_core::EngineIdentity {
            subject: principal.subject.clone(),
            token: engine_token.cloned(),
        }
    });
    let result = if body.preview {
        engine.execute_preview(request, identity.as_ref()).await?
    } else if let Some(identity) = identity {
        engine.execute_as_verified(request, &identity).await?
    } else {
        engine.execute(request).await?
    };
    Ok((result, binding.catalog.clone()))
}

fn resolve_catalog_binding<'a>(
    state: &'a AppState,
    engine_id: &EngineId,
    body: &QueryBody,
) -> Result<&'a aster_core::CatalogBindingConfig, CoreError> {
    if let Some(context) = &body.catalog_context {
        if state
            .catalogs
            .get(&CatalogId::new(context.clone()))
            .is_none()
        {
            return Err(CoreError::NotFound("unknown catalog context".into()));
        }
    }

    let mut matches = state.config.catalog_bindings.iter().filter(|binding| {
        binding.engine == engine_id.0
            && match &body.catalog_context {
                Some(context) => binding.catalog == *context,
                None => match body
                    .catalog
                    .as_ref()
                    .or(state.config.default_catalog.as_ref())
                {
                    Some(legacy) => binding.native_catalog == *legacy || binding.catalog == *legacy,
                    None => true,
                },
            }
    });
    let binding = matches.next().ok_or_else(|| {
        if body.catalog_context.is_some() {
            CoreError::Unauthorized("engine is not connected to selected catalog".into())
        } else {
            CoreError::Invalid("no unique catalog context for engine".into())
        }
    })?;
    if matches.next().is_some() {
        return Err(CoreError::Invalid(
            "ambiguous catalog context for engine".into(),
        ));
    }
    if state
        .catalogs
        .get(&CatalogId::new(binding.catalog.clone()))
        .is_none()
    {
        return Err(CoreError::NotFound(
            "configured catalog context is unknown".into(),
        ));
    }
    if let Some(alias) = &body.catalog {
        if alias != &binding.native_catalog {
            return Err(CoreError::Invalid(
                "SQL catalog conflicts with selected context".into(),
            ));
        }
    }
    Ok(binding)
}

pub(crate) fn protected_catalogs_present(state: &AppState) -> bool {
    state
        .config
        .catalog_bindings
        .iter()
        .any(|binding| binding.policy == aster_core::BindingPolicy::Protected)
}

/// Dev-only opt-in for the identity simulation: a protected binding normally
/// hides catalog and engine names because there is no metadata policy. With
/// this flag the reader may see names, while execution still goes through
/// `execute_as_verified` and the backend token. Do not enable it in a shared
/// deployment without a real per-user metadata policy.
fn allow_protected_metadata() -> bool {
    std::env::var("ASTER_ALLOW_PROTECTED_METADATA").is_ok_and(|value| value == "1")
}

fn managed_compute(
    policy: &aster_core::AccessPolicy,
    principal: &Principal,
    binding: &aster_core::CatalogBindingConfig,
) -> bool {
    binding.policy == aster_core::BindingPolicy::Protected
        && policy.compute(principal, &binding.catalog, &binding.engine)
}

pub(crate) fn catalog_metadata_visible(state: &AppState, principal: &Principal, id: &str) -> bool {
    if let Some(policy) = &state.access {
        return policy.visible(principal, id);
    }
    let allow_protected = allow_protected_metadata();
    if !allow_protected && protected_catalogs_present(state) {
        return false;
    }
    state.config.catalog_bindings.iter().any(|binding| {
        binding.catalog == id
            && (binding.policy == aster_core::BindingPolicy::Unprotected || allow_protected)
    })
}

pub(crate) fn require_catalog_metadata(
    state: &AppState,
    principal: &Principal,
    id: &str,
) -> Result<(), CoreError> {
    if catalog_metadata_visible(state, principal, id) {
        Ok(())
    } else {
        Err(CoreError::Unauthorized(
            "catalog metadata requires backend user policy".into(),
        ))
    }
}

pub(crate) fn require_unscoped_metadata(state: &AppState) -> Result<(), CoreError> {
    if state.access.is_some()
        || protected_catalogs_present(state)
        || (state.config.catalog_bindings.is_empty() && !state.contracts.is_empty())
    {
        Err(CoreError::Unauthorized(
            "unscoped metadata lacks an explicit catalog policy".into(),
        ))
    } else {
        Ok(())
    }
}

/// Resolve the caller: an SSO session cookie first, then the pre-SSO dev seam
/// (headers or `aster_subject`/`aster_roles` cookies) when dev login is enabled.
pub(crate) async fn principal(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<Principal, ApiError> {
    Ok(principal_with_session(state, headers).await?.0)
}

/// The provenance bit requires a stored session created after verified OIDC
/// identity. A cookie alone, a legacy/dev session, or a header cannot set it.
/// A provider access token rides only with a verified session and is returned
/// only while it is still valid.
pub(crate) async fn principal_with_session(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(Principal, bool, Option<aster_core::EngineToken>), ApiError> {
    if let Some(sid) = cookie(headers, "aster_session") {
        match state.sessions.get(&sid, now()).await {
            Ok(Some(record)) => {
                let verified_session = record.verified;
                let engine_token = if record.verified {
                    record.engine_token.filter(|token| token.expires_at > now())
                } else {
                    None
                };
                let mut principal = Principal {
                    subject: record.subject,
                    roles: record.roles,
                    groups: record.groups,
                    user_uuid: record.user_uuid,
                    display_name: record.display_name,
                };
                if state.access.is_some() {
                    if !verified_session {
                        return Err(
                            CoreError::Unauthorized("verified session required".into()).into()
                        );
                    }
                    principal = current_identity::managed_principal(state, &principal).await?;
                }
                return Ok((principal, verified_session, engine_token));
            }
            // Fail closed (D20): an unknown, revoked or expired session is not a
            // signed-in caller, and a store failure must not fall through to the
            // dev seam.
            Ok(None) => return Err(CoreError::Unauthorized("session expired".into()).into()),
            Err(error) => {
                tracing::error!(%error, "session store unavailable");
                return Err(CoreError::Unauthorized("session store unavailable".into()).into());
            }
        }
    }

    if state.access.is_some() || !state.dev_login {
        return Err(CoreError::Unauthorized("sign in required".into()).into());
    }

    let subject = headers
        .get("x-aster-subject")
        .and_then(|value| value.to_str().ok())
        .map(|value| value.to_string())
        .or_else(|| cookie(headers, "aster_subject"))
        .ok_or_else(|| CoreError::Unauthorized("missing x-aster-subject".into()))?;

    let roles = headers
        .get("x-aster-roles")
        .and_then(|value| value.to_str().ok())
        .map(|value| value.to_string())
        .or_else(|| cookie(headers, "aster_roles"))
        .map(|value| value.split(',').filter_map(parse_role).collect())
        .unwrap_or_else(|| vec![Role::Editor]);

    Ok((
        Principal {
            subject,
            roles,
            groups: vec![],
            user_uuid: None,
            display_name: None,
        },
        false,
        None,
    ))
}

/// The caller's provider token value, when its session is verified and the
/// token is unexpired. A protected catalog browses with it and refuses when it
/// is absent; every other catalog ignores it. A missing or invalid session
/// yields `None` here — the protected catalog then refuses rather than falling
/// back to a server credential.
pub(crate) async fn session_provider_token(
    state: &AppState,
    headers: &HeaderMap,
) -> Option<String> {
    principal_with_session(state, headers)
        .await
        .ok()
        .and_then(|(_, _, token)| token)
        .map(|token| token.value)
}

pub(crate) fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or_default()
}

pub(crate) fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(header::COOKIE)?
        .to_str()
        .ok()?
        .split(';')
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value.to_string())
}

fn parse_role(value: &str) -> Option<Role> {
    match value.trim() {
        "viewer" => Some(Role::Viewer),
        "editor" => Some(Role::Editor),
        "admin" => Some(Role::Admin),
        _ => None,
    }
}

async fn list_audit(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Json<Vec<AuditEvent>>, ApiError> {
    let principal = principal(&state, &headers).await?;
    authorize(&principal, aster_core::Action::Administer)?;
    Ok(Json(state.audit.events().await?))
}

async fn healthz() -> &'static str {
    "ok"
}

/// Probe runtime stores even when all shared grants come from a file.
async fn readyz(State(state): State<Arc<AppState>>) -> (StatusCode, &'static str) {
    let metadata = if state.access.is_some() {
        state.grants.ready().await.is_ok()
    } else {
        state
            .grants
            .allowed("readiness-probe", &EngineId::new("readiness-probe"))
            .await
            .is_ok()
    };
    let sessions = state.sessions.get("readiness-probe", now()).await.is_ok();
    if metadata && sessions {
        (StatusCode::OK, "ok")
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, "dependency unavailable")
    }
}

/// Where this subject left off. Any signed-in user may keep their own place;
/// the subject always comes from the session, never from the body.
async fn get_state(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Json<WorkingState>, ApiError> {
    let principal = principal(&state, &headers).await?;
    let state = state.user_state.get(&principal.subject).await?;
    Ok(Json(state.unwrap_or_default()))
}

async fn put_state(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<WorkingState>,
) -> Result<Json<WorkingState>, ApiError> {
    let principal = principal(&state, &headers).await?;
    authorize(&principal, aster_core::Action::ReadNotebook)?;
    state.user_state.put(&principal.subject, &body).await?;
    Ok(Json(body))
}

async fn list_engines(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<EngineListQuery>,
) -> Result<Json<Vec<EngineSummary>>, ApiError> {
    let principal = principal(&state, &headers).await?;
    let mut summaries = Vec::new();
    for engine in available_engines(&state, &principal, query.catalog_context.as_deref()).await? {
        let info = engine.info().clone();
        summaries.push(EngineSummary {
            id: info.id,
            kind: info.kind,
            endpoint: if state.access.is_some() {
                String::new()
            } else {
                info.endpoint
            },
            routing_group: if state.access.is_some() {
                None
            } else {
                info.routing_group
            },
            health: engine.health().await,
        });
    }
    Ok(Json(summaries))
}

#[derive(Default, Deserialize)]
struct EngineListQuery {
    catalog_context: Option<String>,
}

pub(crate) async fn available_engines(
    state: &AppState,
    principal: &Principal,
    requested_context: Option<&str>,
) -> Result<Vec<Arc<dyn aster_core::QueryEngine>>, CoreError> {
    authorize(principal, aster_core::Action::ReadNotebook)?;
    if let Some(context) = requested_context {
        require_catalog_metadata(state, principal, context)?;
    }
    if state.config.catalog_bindings.is_empty() {
        return Err(CoreError::Invalid(
            "no catalog-to-engine binding configured".into(),
        ));
    }
    let mut candidates: std::collections::HashSet<&str> = state
        .config
        .catalog_bindings
        .iter()
        .filter(|binding| {
            requested_context
                .or(state.config.default_catalog.as_deref())
                .is_none_or(|value| binding.catalog == value || binding.native_catalog == value)
        })
        .map(|binding| binding.catalog.as_str())
        .collect();
    if let Some(context) = requested_context {
        if state.catalogs.get(&CatalogId::new(context)).is_none() {
            return Err(CoreError::NotFound("unknown catalog context".into()));
        }
        candidates = std::iter::once(context).collect();
    }

    let mut available = Vec::new();
    for engine in state.engines.list() {
        let id = &engine.info().id;
        if state.config.catalog_bindings.iter().any(|binding| {
            candidates.contains(binding.catalog.as_str())
                && binding.engine == id.0
                && match &state.access {
                    Some(policy) => managed_compute(policy, principal, binding),
                    None => {
                        binding.policy == aster_core::BindingPolicy::Unprotected
                            || allow_protected_metadata()
                    }
                }
        }) && (state.access.is_some() || state.grants.allowed(&principal.subject, id).await?)
        {
            available.push(engine);
        }
    }
    Ok(available)
}

async fn list_catalogs(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Json<Vec<CatalogSummary>>, ApiError> {
    let principal = principal(&state, &headers).await?;
    authorize(&principal, aster_core::Action::ReadNotebook)?;
    let mut summaries = Vec::new();
    for catalog in state.catalogs.list() {
        if !catalog_inventory::visible(&state, &principal, &headers, &catalog.id().0).await {
            continue;
        }
        summaries.push(CatalogSummary {
            id: catalog.id().clone(),
            kind: catalog.kind().to_string(),
            health: catalog.health().await,
        });
    }
    Ok(Json(summaries))
}

async fn list_contracts(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Json<Vec<DataContract>>, ApiError> {
    let principal = principal(&state, &headers).await?;
    authorize(&principal, aster_core::Action::ReadNotebook)?;
    require_unscoped_metadata(&state)?;
    Ok(Json(state.contracts.as_ref().clone()))
}

async fn run_query(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<QueryBody>,
) -> Result<Json<aster_core::QueryResult>, ApiError> {
    let (principal, verified_session, engine_token) =
        principal_with_session(&state, &headers).await?;
    let result = execute_query(
        &state,
        &principal,
        verified_session,
        engine_token.as_ref(),
        &body,
    )
    .await?;
    if let (Some(notebook), Some(cell)) = (body.notebook.as_deref(), body.cell.as_deref()) {
        let columns: Vec<String> = result
            .columns
            .iter()
            .map(|column| column.name.clone())
            .collect();
        let rows_json: Vec<String> = result
            .rows
            .iter()
            .filter_map(|row| serde_json::to_string(row).ok())
            .collect();
        /* Bookkeeping for the notebook session exchange: a failure here must
        never fail a run that already succeeded. */
        if let Err(error) = exchange::record_result(
            &state,
            &principal,
            notebook,
            cell,
            &columns,
            &rows_json,
            result.truncated,
        )
        .await
        {
            tracing::warn!(%error, "cell result was not recorded for the session exchange");
        }
    }
    Ok(Json(result))
}

async fn list_namespaces(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Vec<aster_core::Namespace>>, ApiError> {
    let principal = principal(&state, &headers).await?;
    authorize(&principal, aster_core::Action::ReadNotebook)?;
    require_catalog_metadata(&state, &principal, &id)?;
    Ok(Json(
        catalog_inventory::namespaces(&state, &principal, &headers, &id).await?,
    ))
}

async fn list_tables(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path((id, namespace)): Path<(String, String)>,
) -> Result<Json<Vec<aster_core::TableDescriptor>>, ApiError> {
    let principal = principal(&state, &headers).await?;
    authorize(&principal, aster_core::Action::ReadNotebook)?;
    require_catalog_metadata(&state, &principal, &id)?;
    if state.compiled_contracts.is_none() {
        let catalog = state
            .catalogs
            .get(&CatalogId::new(id))
            .ok_or_else(|| CoreError::NotFound("unknown catalog".into()))?;
        let token = session_provider_token(&state, &headers).await;
        return Ok(Json(
            catalog
                .list_table_descriptors_as(&namespace, token.as_deref())
                .await?,
        ));
    }
    let segments = aster_core::catalog::namespace_segments(&namespace, &[])?;
    Ok(Json(
        catalog_inventory::tables(&state, &principal, &headers, &id, &segments).await?,
    ))
}

#[derive(Deserialize, Default)]
struct CatalogTreeQuery {
    catalog: Option<String>,
    namespace: Option<String>,
    all: Option<bool>,
}

fn catalog_entity(
    catalog: String,
    namespace: Option<String>,
    table: Option<String>,
) -> Result<crate::catalog_assets::Entity, CoreError> {
    let namespace = namespace
        .as_deref()
        .map(web::decode_namespace)
        .transpose()?;
    match (namespace, table) {
        (Some(namespace), Some(table)) => Ok(crate::catalog_assets::Entity::Table {
            catalog,
            namespace,
            table,
        }),
        (Some(namespace), None) => Ok(crate::catalog_assets::Entity::Schema { catalog, namespace }),
        (None, None) => Ok(crate::catalog_assets::Entity::Catalog { catalog }),
        (None, Some(_)) => Err(CoreError::Invalid(
            "catalog table requires a namespace".into(),
        )),
    }
}

async fn require_entity_visible(
    state: &AppState,
    principal: &Principal,
    headers: &HeaderMap,
    entity: &crate::catalog_assets::Entity,
) -> Result<(), CoreError> {
    let catalog = match entity {
        crate::catalog_assets::Entity::Catalog { catalog }
        | crate::catalog_assets::Entity::Schema { catalog, .. }
        | crate::catalog_assets::Entity::Table { catalog, .. } => catalog,
    };
    if !catalog_inventory::visible(state, principal, headers, catalog).await {
        return Err(CoreError::Unauthorized(
            "catalog entity is not available".into(),
        ));
    }
    match entity {
        crate::catalog_assets::Entity::Catalog { .. } => Ok(()),
        crate::catalog_assets::Entity::Schema { namespace, .. } => {
            let contains = |entries: &[aster_core::Namespace]| {
                entries.iter().any(|entry| {
                    aster_core::catalog::namespace_segments(&entry.name, &entry.segments)
                        .is_ok_and(|segments| segments == *namespace)
                })
            };
            let top = catalog_inventory::namespaces(state, principal, headers, catalog).await?;
            if contains(&top) {
                return Ok(());
            }
            // A nested namespace is the direct child of its parent namespace.
            if namespace.len() > 1 {
                let parent = &namespace[..namespace.len() - 1];
                let children =
                    catalog_inventory::child_namespaces(state, principal, headers, catalog, parent)
                        .await?;
                if contains(&children) {
                    return Ok(());
                }
            }
            Err(CoreError::Unauthorized(
                "catalog entity is not available".into(),
            ))
        }
        crate::catalog_assets::Entity::Table {
            namespace, table, ..
        } => {
            let available =
                catalog_inventory::tables(state, principal, headers, catalog, namespace).await?;
            if available.iter().any(|entry| entry.table.name == *table) {
                Ok(())
            } else {
                Err(CoreError::Unauthorized(
                    "catalog entity is not available".into(),
                ))
            }
        }
    }
}

fn catalog_level(namespace: Option<&str>, table: Option<&str>) -> &'static str {
    match (namespace, table) {
        (Some(_), Some(_)) => "table",
        (Some(_), None) => "schema",
        _ => "catalog",
    }
}

fn names_table(sql: &str, table: &str) -> bool {
    let sql = sql.to_lowercase();
    let table = table.to_lowercase();
    let mut start = 0;
    while let Some(index) = sql[start..].find(&table) {
        let at = start + index;
        let before = sql[..at].chars().next_back();
        let after = sql[at + table.len()..].chars().next();
        let boundary = |character: Option<char>| {
            character.is_none_or(|character| !(character.is_alphanumeric() || character == '_'))
        };
        if boundary(before) && boundary(after) {
            return true;
        }
        start = at + table.len();
    }
    false
}

/// Bound on the recursive `all=true` catalog tree. The response feeds the
/// browser search index, so it must stay finite: at most
/// `ALL_TREE_MAX_NAMESPACES` namespaces per catalog, and `ALL_TREE_MAX_DEPTH`
/// levels of child expansion below the top level. The top level is listed,
/// then each expansion lists the next level, so nine namespace levels are
/// listed in total (the top level plus eight expansions) and a table at the
/// ninth is still indexed. The namespace ceiling matches the descriptor ceiling
/// used for one namespace elsewhere, so a flat catalog the adapter can
/// enumerate stays unchanged. `docs/catalogs-and-compute.md` states the same
/// depth bound; keep the two sentences identical.
const ALL_TREE_MAX_DEPTH: usize = 8;
const ALL_TREE_MAX_NAMESPACES: usize = 4096;

/// Breadth-first namespace walk for the bounded `all=true` tree. Each entry
/// carries its own tables. A flat catalog yields exactly its top-level list,
/// so its response is unchanged.
async fn catalog_tree_all(
    state: &AppState,
    principal: &Principal,
    headers: &HeaderMap,
    id: &str,
) -> Vec<serde_json::Value> {
    let mut rendered = Vec::new();
    let mut queue: std::collections::VecDeque<(Vec<String>, usize)> =
        std::collections::VecDeque::new();
    queue.push_back((Vec::new(), 0));
    while let Some((parent, depth)) = queue.pop_front() {
        let children = if parent.is_empty() {
            catalog_inventory::namespaces(state, principal, headers, id)
                .await
                .unwrap_or_default()
        } else {
            catalog_inventory::child_namespaces(state, principal, headers, id, &parent)
                .await
                .unwrap_or_default()
        };
        for child in children {
            if rendered.len() >= ALL_TREE_MAX_NAMESPACES {
                return rendered;
            }
            let Ok(segments) =
                aster_core::catalog::namespace_segments(&child.name, &child.segments)
            else {
                continue;
            };
            let Ok(token) = web::namespace_token(&segments) else {
                continue;
            };
            let mut tables = Vec::new();
            if let Ok(entries) =
                catalog_inventory::tables(state, principal, headers, id, &segments).await
            {
                for table in entries {
                    tables.push(serde_json::json!({
                        "name": table.table.name,
                        "format": table.format,
                        "schemaAvailable": table.schema_available,
                    }));
                }
            }
            rendered.push(serde_json::json!({
                "name": child.name,
                "token": token,
                "tables": tables,
            }));
            if depth < ALL_TREE_MAX_DEPTH {
                queue.push_back((segments, depth + 1));
            }
        }
    }
    rendered
}

async fn catalog_tree(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<CatalogTreeQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let principal = principal(&state, &headers).await?;
    authorize(&principal, aster_core::Action::ReadNotebook)?;
    if query.all == Some(true) {
        let mut catalogs = Vec::new();
        for catalog in state.catalogs.list() {
            let id = catalog.id().to_string();
            if !catalog_inventory::visible(&state, &principal, &headers, &id).await {
                continue;
            }
            let namespaces = catalog_tree_all(&state, &principal, &headers, &id).await;
            catalogs.push(serde_json::json!({
                "id": id,
                "kind": catalog.kind(),
                "health": catalog.health().await,
                "namespaces": namespaces,
            }));
        }
        return Ok(Json(serde_json::json!({
            "catalogs": catalogs,
            "all": true,
        })));
    }
    if let Some(catalog) = query.catalog.as_deref() {
        require_catalog_metadata(&state, &principal, catalog)?;
        if let Some(namespace) = query.namespace.as_deref() {
            let segments = web::decode_namespace(namespace)?;
            let tables =
                catalog_inventory::tables(&state, &principal, &headers, catalog, &segments).await?;
            let children = catalog_inventory::child_namespaces(
                &state, &principal, &headers, catalog, &segments,
            )
            .await?;
            let mut child_namespaces = Vec::new();
            for child in children {
                let child_segments =
                    aster_core::catalog::namespace_segments(&child.name, &child.segments)?;
                child_namespaces.push(serde_json::json!({
                    "name": child.name,
                    "token": web::namespace_token(&child_segments)?,
                    "segments": child_segments,
                }));
            }
            return Ok(Json(serde_json::json!({
                "catalog": catalog,
                "namespace": namespace,
                "namespaces": child_namespaces,
                "tables": tables.iter().map(|descriptor| serde_json::json!({
                    "name": descriptor.table.name,
                    "format": descriptor.format,
                    "schemaAvailable": descriptor.schema_available,
                })).collect::<Vec<_>>(),
            })));
        }
        let namespaces =
            catalog_inventory::namespaces(&state, &principal, &headers, catalog).await?;
        let mut rendered = Vec::new();
        for namespace in namespaces {
            let segments =
                aster_core::catalog::namespace_segments(&namespace.name, &namespace.segments)?;
            rendered.push(serde_json::json!({
                "name": namespace.name,
                "token": web::namespace_token(&segments)?,
                "segments": segments,
            }));
        }
        return Ok(Json(serde_json::json!({
            "catalog": catalog,
            "namespaces": rendered,
        })));
    }
    let mut catalogs = Vec::new();
    for catalog in state.catalogs.list() {
        let id = catalog.id().to_string();
        if !catalog_inventory::visible(&state, &principal, &headers, &id).await {
            continue;
        }
        catalogs.push(serde_json::json!({
            "id": id,
            "kind": catalog.kind(),
            "semanticViews": catalog.public_semantic_views(),
            "health": catalog.health().await,
        }));
    }
    Ok(Json(serde_json::json!({
        "catalogs": catalogs,
        "docsEnabled": state.catalog_assets.is_some(),
    })))
}

#[derive(Deserialize)]
struct CatalogDetailQuery {
    facet: Option<String>,
    expected_digest: Option<String>,
    catalog: String,
    namespace: Option<String>,
    table: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PreviewRequest {}

async fn catalog_preview(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<CatalogDetailQuery>,
    Json(_body): Json<PreviewRequest>,
) -> Result<Response, ApiError> {
    if query.facet.as_deref() != Some("preview") {
        return Err(CoreError::Invalid("expected preview".into()).into());
    }
    let principal = principal(&state, &headers).await?;
    let result = catalog_analysis::inspect(&state, &principal, &headers, query).await?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(result)).into_response())
}

async fn catalog_detail(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<CatalogDetailQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let principal = principal(&state, &headers).await?;
    if let Some(facet) = &query.facet {
        if facet != "lineage" {
            return Err(CoreError::Invalid("unknown read-only table facet".into()).into());
        }
        return Ok(Json(
            catalog_analysis::inspect(&state, &principal, &headers, query).await?,
        ));
    }
    authorize(&principal, aster_core::Action::ReadNotebook)?;
    require_catalog_metadata(&state, &principal, &query.catalog)?;
    let entity = catalog_entity(
        query.catalog.clone(),
        query.namespace.clone(),
        query.table.clone(),
    )?;
    require_entity_visible(&state, &principal, &headers, &entity).await?;
    let level = catalog_level(query.namespace.as_deref(), query.table.as_deref());

    let catalog = state
        .catalogs
        .get(&CatalogId::new(query.catalog.clone()))
        .ok_or_else(|| CoreError::NotFound("unknown catalog".into()))?;
    let namespace_segments = query
        .namespace
        .as_deref()
        .map(web::decode_namespace)
        .transpose()?;
    let mut details = serde_json::json!({
        "catalog": query.catalog,
        "kind": catalog.kind(),
        "health": catalog.health().await,
    });
    let mut selected_descriptor = None;
    if let Some(segments) = namespace_segments.as_deref() {
        details["namespace"] = serde_json::json!(segments.join("."));
        let tables =
            catalog_inventory::tables(&state, &principal, &headers, &query.catalog, segments)
                .await?;
        details["tableCount"] = serde_json::json!(tables.len());
        details["tables"] = serde_json::json!(tables
            .iter()
            .map(|entry| entry.table.name.clone())
            .collect::<Vec<_>>());
        if let Some(table_name) = query.table.as_deref() {
            let descriptor = tables
                .iter()
                .find(|entry| entry.table.name == table_name)
                .ok_or_else(|| CoreError::NotFound("unknown table".into()))?;
            selected_descriptor = Some(descriptor.clone());
            details["table"] = serde_json::json!(descriptor.table.name);
            details["format"] = serde_json::json!(descriptor.format);
            details["baseLocation"] = serde_json::json!(descriptor.base_location);
            details["schemaAvailable"] = serde_json::json!(descriptor.schema_available);
            if descriptor.schema_available {
                let token = session_provider_token(&state, &headers).await;
                let (schema, view) = catalog
                    .table_details_as(&descriptor.table, token.as_deref())
                    .await?;
                if let Some(view) = view {
                    details["semanticView"] = serde_json::json!(view);
                }
                details["columns"] = serde_json::json!(schema.columns);
            }
        }
    }

    let selected_table = selected_descriptor.as_ref().map(|d| &d.table);
    let contract =
        if let Some(table) = selected_table.filter(|_| state.compiled_contracts.is_some()) {
            let current = contract_reads::caller(&state, &headers).await?;
            catalog_analysis::contract(
                &state,
                &current,
                &headers,
                &query.catalog,
                table,
                &details["columns"],
            )
            .await
        } else {
            None
        };
    let projection = contract
        .as_ref()
        .map(catalog_analysis::projection)
        .unwrap_or_default();
    let mut engines = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for binding in state
        .config
        .catalog_bindings
        .iter()
        .filter(|binding| binding.catalog == query.catalog)
    {
        if !seen.insert(binding.engine.clone()) {
            continue;
        }
        let engine_id = EngineId::new(binding.engine.clone());
        let granted = match &state.access {
            Some(policy) if managed_compute(policy, &principal, binding) => true,
            Some(_) => continue,
            None => state.grants.allowed(&principal.subject, &engine_id).await?,
        };
        let health = match state.engines.get(&engine_id) {
            Some(engine) => engine.health().await,
            None => Health::Unavailable,
        };
        let draft = selected_table
            .filter(|table| {
                granted
                    && catalog.authoritative_inventory()
                    && table.namespace_segments.len() == 1
                    && details["schemaAvailable"] == true
                    && (state.compiled_contracts.is_none() || !projection.is_empty())
            })
            .and_then(|table| {
                let engine = state.engines.get(&engine_id)?;
                catalog_analysis::select_sql(
                    engine.identifier_quote(),
                    &binding.native_catalog,
                    table,
                    &projection,
                    50,
                )
            });
        engines.push(serde_json::json!({
            "id": binding.engine,
            "granted": granted,
            "draftSql": draft,
            "health": health,
        }));
    }
    if let Some((binding, _)) = selected_descriptor
        .as_ref()
        .and_then(|descriptor| catalog_analysis::preview_engine(&state, &query.catalog, descriptor))
    {
        if engines
            .iter()
            .any(|entry| entry["id"] == binding.engine && entry["draftSql"].is_string())
        {
            details["previewEngine"] = serde_json::json!(binding.engine);
        }
    }
    let permissions = serde_json::json!({
        "metadata": "visible",
        "engines": engines,
        "contract": contract,
    });

    let (docs, asset_history, assets) = if let Some(store) = state.catalog_assets.clone() {
        let store_for_doc = store.clone();
        let entity_for_doc = entity.clone();
        let document = tokio::task::spawn_blocking(move || store_for_doc.document(&entity_for_doc))
            .await
            .map_err(|_| CoreError::Storage("catalog document task failed".into()))??;
        let store_for_history = store.clone();
        let entity_for_history = entity.clone();
        let history =
            tokio::task::spawn_blocking(move || store_for_history.history(&entity_for_history))
                .await
                .map_err(|_| CoreError::Storage("catalog history task failed".into()))??;
        let store_for_assets = store;
        let entity_for_assets = entity.clone();
        let assets =
            tokio::task::spawn_blocking(move || store_for_assets.assets(&entity_for_assets))
                .await
                .map_err(|_| CoreError::Storage("catalog asset task failed".into()))??;
        (
            serde_json::json!({
                "enabled": true,
                "markdown": document.as_ref().map(|doc| doc.markdown.clone()).unwrap_or_default(),
                "revision": document.as_ref().and_then(|doc| doc.revision.clone()),
                "path": document.as_ref().map(|doc| doc.path.clone()),
            }),
            history,
            assets,
        )
    } else {
        (
            serde_json::json!({"enabled": false, "markdown": "", "revision": null}),
            Vec::new(),
            Vec::new(),
        )
    };

    let audit = state.audit.events().await?;
    let namespace_label = namespace_segments
        .as_deref()
        .map(|segments| segments.join("."));
    let table_lower = query.table.as_deref().map(str::to_lowercase);
    let queries = audit
        .into_iter()
        .filter(|event| event.subject == principal.subject)
        .filter(|event| event.catalog.as_deref() == Some(query.catalog.as_str()))
        .filter(|event| {
            state.access.is_none() || engines.iter().any(|engine| engine["id"] == event.engine.0)
        })
        .filter(|event| {
            namespace_label.as_deref().is_none_or(|namespace| {
                event.schema.as_deref().is_some_and(|schema| {
                    namespace == schema || namespace.contains(schema) || schema.contains(namespace)
                })
            })
        })
        .filter(|event| {
            table_lower
                .as_deref()
                .is_none_or(|table| names_table(&event.sql, table))
        })
        .rev()
        .take(20)
        .map(|event| {
            serde_json::json!({
                "engine": event.engine.0,
                "catalog": event.catalog,
                "schema": event.schema,
                "sql": event.sql,
                "ok": event.ok,
                "rowCount": event.row_count,
                "latencyMs": event.latency_ms,
            })
        })
        .collect::<Vec<_>>();

    Ok(Json(serde_json::json!({
        "level": level,
        "entity": {
            "catalog": query.catalog,
            "namespace": query.namespace,
            "table": query.table,
        },
        "details": details,
        "permissions": permissions,
        "docs": docs,
        "history": {
            "docs": asset_history,
            "queries": queries,
        },
        "assets": assets,
    })))
}

#[derive(Deserialize)]
struct CatalogDocsQuery {
    catalog: String,
    namespace: Option<String>,
    table: Option<String>,
    revision: Option<String>,
}

async fn catalog_docs(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<CatalogDocsQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let principal = principal(&state, &headers).await?;
    authorize(&principal, aster_core::Action::ReadNotebook)?;
    require_catalog_metadata(&state, &principal, &query.catalog)?;
    let entity = catalog_entity(query.catalog, query.namespace, query.table)?;
    require_entity_visible(&state, &principal, &headers, &entity).await?;
    let store = state
        .catalog_assets
        .clone()
        .ok_or_else(|| CoreError::Invalid("catalog asset checkout is not configured".into()))?;
    let revision = query.revision;
    let document = tokio::task::spawn_blocking(move || match revision.as_deref() {
        Some(oid) => store.revision_document(&entity, oid).map(Some),
        None => store.document(&entity),
    })
    .await
    .map_err(|_| CoreError::Storage("catalog document task failed".into()))??;
    Ok(Json(match document {
        Some(document) => serde_json::json!({"enabled": true, "document": document}),
        None => serde_json::json!({"enabled": true, "document": null}),
    }))
}

#[derive(Deserialize)]
struct CatalogDocsBody {
    catalog: String,
    namespace: Option<String>,
    table: Option<String>,
    markdown: String,
    #[serde(rename = "expectedRevision")]
    expected_revision: Option<String>,
}

async fn save_catalog_docs(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<CatalogDocsBody>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let principal = principal(&state, &headers).await?;
    authorize(&principal, aster_core::Action::WriteNotebook)?;
    require_catalog_metadata(&state, &principal, &body.catalog)?;
    let entity = catalog_entity(body.catalog, body.namespace, body.table)?;
    require_entity_visible(&state, &principal, &headers, &entity).await?;
    let store = state
        .catalog_assets
        .clone()
        .ok_or_else(|| CoreError::Invalid("catalog asset checkout is not configured".into()))?;
    let subject = principal.subject.clone();
    let markdown = body.markdown;
    let expected = body.expected_revision;
    let document = tokio::task::spawn_blocking(move || {
        store.save(&entity, &markdown, expected.as_deref(), &subject)
    })
    .await
    .map_err(|_| CoreError::Storage("catalog document task failed".into()))??;
    Ok(Json(serde_json::json!({"document": document})))
}

#[derive(Deserialize)]
struct CatalogAssetQuery {
    catalog: String,
    namespace: Option<String>,
    table: Option<String>,
    name: String,
}

async fn catalog_asset(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<CatalogAssetQuery>,
) -> Result<Response, ApiError> {
    let principal = principal(&state, &headers).await?;
    authorize(&principal, aster_core::Action::ReadNotebook)?;
    require_catalog_metadata(&state, &principal, &query.catalog)?;
    let entity = catalog_entity(query.catalog, query.namespace, query.table)?;
    require_entity_visible(&state, &principal, &headers, &entity).await?;
    let store = state
        .catalog_assets
        .clone()
        .ok_or_else(|| CoreError::NotFound("catalog asset checkout".into()))?;
    let name = query.name;
    let (bytes, content_type) =
        tokio::task::spawn_blocking(move || store.read_asset(&entity, &name))
            .await
            .map_err(|_| CoreError::Storage("catalog asset task failed".into()))??;
    Ok((
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, "private, max-age=60"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; sandbox",
            ),
            (header::CONTENT_DISPOSITION, "inline"),
        ],
        bytes,
    )
        .into_response())
}

async fn list_notebooks(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Json<Vec<String>>, ApiError> {
    let principal = principal(&state, &headers).await?;
    authorize(&principal, aster_core::Action::ReadNotebook)?;
    Ok(Json(state.owned_notebooks(&principal.subject).await?))
}

#[derive(Deserialize)]
pub(crate) struct CompleteQuery {
    /// Browser callers send just the identifier fragment. Legacy GET also accepts SQL.
    sql: String,
    target: Option<ai::SqlTarget>,
    #[serde(rename = "contractSelection")]
    selection: Option<aster_core::conversation::ContractSelection>,
}

#[derive(Serialize)]
struct Candidate {
    label: String,
    kind: &'static str,
    /// What to put in the cell: the label quoted when it is not a plain SQL
    /// identifier (a catalog like `polaris-local` has to be `"polaris-local"`).
    insert: String,
}

/// Quoted when it has to be: `polaris-local` is a catalog name, not an identifier.
fn insert_text(label: &str) -> String {
    let mut chars = label.chars();
    let plain = matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_');
    if plain {
        label.to_string()
    } else {
        format!("\"{}\"", label.replace('"', "\"\""))
    }
}

fn candidate(label: String, kind: &'static str) -> Candidate {
    let insert = insert_text(&label);
    Candidate {
        label,
        kind,
        insert,
    }
}

/// Offered when the caret is not inside a dotted name. Kept short on purpose:
/// the point of the list is the namespace objects, not a full grammar.
const SQL_KEYWORDS: &[&str] = &[
    "SELECT",
    "FROM",
    "WHERE",
    "GROUP BY",
    "ORDER BY",
    "HAVING",
    "LIMIT",
    "JOIN",
    "LEFT JOIN",
    "INNER JOIN",
    "ON",
    "AS",
    "WITH",
    "UNION",
    "DISTINCT",
    "CREATE TABLE",
    "CREATE SCHEMA",
    "INSERT INTO",
    "DESCRIBE",
    "SHOW SCHEMAS",
    "SHOW TABLES",
    "EXPLAIN",
];

/// The dotted path the caret sits in: `select * from polaris.sales.par` gives
/// `["polaris", "sales", "par"]`, and a trailing dot yields a final empty part.
/// Quotes are kept so `"polaris-local".sales.` parses, then stripped per part.
fn dotted_path(text: &str) -> Vec<&str> {
    let tail = text.trim_end();
    tail.rsplit_once(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '.' | '-' | '"' | '`')))
        .map_or(tail, |(_, suffix)| suffix)
        .split('.')
        .map(|part| part.trim_matches(['"', '`']))
        .collect()
}

async fn complete_editor(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(params): Json<CompleteQuery>,
) -> Result<Json<Vec<Candidate>>, ApiError> {
    let Some(target) = params.target.as_ref() else {
        return complete(State(state), headers, Query(params)).await;
    };
    let principal = if state.compiled_contracts.is_some() && params.selection.is_some() {
        contract_reads::caller(&state, &headers).await?
    } else {
        principal(&state, &headers).await?
    };
    // Resolution checks notebook read, metadata visibility and the exact compute grant.
    let (engine, native) = target.resolve(&state, &principal).await?;
    let quote = engine.identifier_quote();
    let path = dotted_path(&params.sql);
    let prefix = path
        .last()
        .copied()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let mut items = vec![];
    let mut add = |label: &str, kind| {
        if label.to_ascii_lowercase().starts_with(&prefix) {
            let mut value = candidate(label.to_owned(), kind);
            if kind != "keyword"
                && (value.insert != label
                    || SQL_KEYWORDS
                        .iter()
                        .any(|word| word.eq_ignore_ascii_case(label)))
            {
                value.insert = format!(
                    "{quote}{}{quote}",
                    label.replace(quote, &format!("{quote}{quote}"))
                );
            }
            items.push(value);
        }
    };
    if path.len() == 1 {
        for keyword in SQL_KEYWORDS {
            add(keyword, "keyword");
        }
    }
    // Explicit qualifiers may supply the schema but cannot switch the resolved catalog.
    let (namespace, table) = match path.as_slice() {
        [_] => (Some(target.schema.as_str()), None),
        [catalog, _] if *catalog == native => (None, None),
        [schema, _] if *schema == target.schema => (Some(*schema), None),
        [table, _] => (Some(target.schema.as_str()), Some(*table)),
        [catalog, schema, _] if *catalog == native => (Some(*schema), None),
        [schema, table, _] if *schema == target.schema => (Some(*schema), Some(*table)),
        [catalog, schema, table, _] if *catalog == native => (Some(*schema), Some(*table)),
        _ => return Ok(Json(items)),
    };
    if let Some(bundle) = state.compiled_contracts.as_ref() {
        let Some(selection) = params.selection else {
            return Ok(Json(items));
        };
        let token = session_provider_token(&state, &headers).await;
        let data = contract_reads::read_as(
            &state,
            &principal,
            Some((&selection.path, &selection.sha256)),
            token.as_deref(),
        )
        .await?;
        // A partially visible contract cannot supply even a physical table name.
        if data["declared"].pointer(&selection.object).is_none() {
            return Ok(Json(items));
        }
        let mut bindings = bundle
            .physical_bindings
            .iter()
            .flat_map(|config| &config.bindings)
            .filter(|b| b.path == selection.path && b.object == selection.object);
        let Some(binding) = bindings.next() else {
            return Ok(Json(items));
        };
        if bindings.next().is_some()
            || namespace != Some(target.schema.as_str())
            || binding.catalog != target.catalog_context
            || binding.namespace_segments.as_slice() != std::slice::from_ref(&target.schema)
        {
            return Ok(Json(items));
        }
        if let Some(table) = table {
            if table == binding.physical_name {
                if let Some(fields) = data["declared"]
                    .pointer(&selection.object)
                    .and_then(|o| o["properties"].as_array())
                {
                    for field in fields.iter().take(64) {
                        if let Some(name) = field["physicalName"].as_str() {
                            add(name, "column");
                        }
                    }
                }
            }
        } else {
            add(&binding.physical_name, "table");
        }
    } else if state.access.is_some() || protected_catalogs_present(&state) {
        return Ok(Json(items));
    } else if let Some(catalog) = state.catalogs.get(&CatalogId::new(&target.catalog_context)) {
        let Some(namespace) = namespace else {
            for schema in catalog
                .list_namespaces()
                .await
                .unwrap_or_default()
                .iter()
                .take(256)
            {
                add(&schema.name, "schema");
            }
            return Ok(Json(items));
        };
        if !namespace.is_empty() {
            if let Some(table) = table {
                let reference = aster_core::TableRef {
                    namespace: namespace.to_owned(),
                    namespace_segments: vec![],
                    name: table.to_owned(),
                };
                if let Ok(schema) = catalog.table_schema(&reference).await {
                    for field in schema.columns.iter().take(64) {
                        add(&field.name, "column");
                    }
                }
            } else if let Ok(tables) = catalog.list_tables(namespace).await {
                for table in tables.iter().take(256) {
                    add(&table.name, "table");
                }
            }
        }
    }
    Ok(Json(items))
}

/// Completion for the editor. It never fails the request: an unreachable catalog
/// just yields fewer suggestions, because a suggestion list must not interrupt
/// typing — which is also why an unknown catalog is not an error here.
async fn complete(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(params): Query<CompleteQuery>,
) -> Result<Json<Vec<Candidate>>, ApiError> {
    let principal = principal(&state, &headers).await?;
    authorize(&principal, aster_core::Action::ReadNotebook)?;

    let path = dotted_path(&params.sql);
    let (catalog, schema, table, prefix) = match path.as_slice() {
        [prefix] => (None, None, None, *prefix),
        [catalog, prefix] => (Some(*catalog), None, None, *prefix),
        [catalog, schema, prefix] => (Some(*catalog), Some(*schema), None, *prefix),
        [catalog, schema, table, prefix] => (Some(*catalog), Some(*schema), Some(*table), *prefix),
        [] => (None, None, None, ""),
        _ => return Ok(Json(Vec::new())),
    };
    let prefix = prefix.to_ascii_lowercase();
    let wanted = |label: &str| label.to_ascii_lowercase().starts_with(&prefix);

    let mut candidates = Vec::new();
    if state.compiled_contracts.is_some() || state.access.is_some() {
        // Legacy completion has no exact object scope or replay provenance.
        for keyword in SQL_KEYWORDS {
            if wanted(keyword) {
                candidates.push(candidate((*keyword).to_string(), "keyword"));
            }
        }
        return Ok(Json(candidates));
    }
    let Some(catalog) = catalog else {
        for entry in state.catalogs.list() {
            if !catalog_metadata_visible(&state, &principal, &entry.id().0) {
                continue;
            }
            let label = entry.id().0.clone();
            if wanted(&label) {
                candidates.push(candidate(label, "catalog"));
            }
        }
        for keyword in SQL_KEYWORDS {
            if wanted(keyword) {
                candidates.push(candidate((*keyword).to_string(), "keyword"));
            }
        }
        return Ok(Json(candidates));
    };

    if !catalog_metadata_visible(&state, &principal, catalog) {
        return Ok(Json(candidates));
    }

    let Some(entry) = state.catalogs.get(&CatalogId::new(catalog)) else {
        return Ok(Json(candidates));
    };
    match (schema, table) {
        (Some(schema), Some(table)) => {
            let reference = aster_core::TableRef {
                namespace_segments: Vec::new(),
                namespace: schema.to_string(),
                name: table.to_string(),
            };
            for column in entry
                .table_schema(&reference)
                .await
                .map(|schema| schema.columns)
                .unwrap_or_default()
            {
                if wanted(&column.name) {
                    candidates.push(candidate(column.name, "column"));
                }
            }
        }
        (Some(schema), None) => {
            for table in entry.list_tables(schema).await.unwrap_or_default() {
                if wanted(&table.name) {
                    candidates.push(candidate(table.name, "table"));
                }
            }
        }
        (None, _) => {
            for namespace in entry.list_namespaces().await.unwrap_or_default() {
                if wanted(&namespace.name) {
                    candidates.push(candidate(namespace.name, "schema"));
                }
            }
        }
    }
    Ok(Json(candidates))
}

async fn get_notebook(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let principal = principal(&state, &headers).await?;
    authorize(&principal, aster_core::Action::ReadNotebook)?;
    let snapshot = state
        .owned_notebook_snapshot(&id, &principal.subject)
        .await?;
    let mut response = Json(snapshot.notebook).into_response();
    response.headers_mut().insert(
        header::ETAG,
        format!("\"{}\"", snapshot.content_revision)
            .parse()
            .map_err(|_| CoreError::Storage("invalid blob OID header".into()))?,
    );
    Ok(response)
}

fn team_workspaces(state: &AppState) -> Result<&TeamWorkspaces, ApiError> {
    state
        .team_workspaces
        .as_deref()
        .ok_or_else(|| CoreError::NotFound("team notebooks are disabled".into()).into())
}

/// A team workspace requires an actual server-issued session. The development
/// header seam never carries verified membership or a session branch key.
async fn team_session(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(Principal, String), ApiError> {
    let sid = cookie(headers, "aster_session")
        .ok_or_else(|| CoreError::Unauthorized("signed-in session required".into()))?;
    let record = state
        .sessions
        .get(&sid, now())
        .await?
        .ok_or_else(|| CoreError::Unauthorized("session expired".into()))?;
    Ok((
        Principal {
            subject: record.subject,
            roles: record.roles,
            groups: record.groups,
            user_uuid: record.user_uuid,
            display_name: None,
        },
        sid,
    ))
}

/// The local workspace still uses session path claims to locate its checkout.
/// Once a current identity reader is configured, the configured membership policy
/// must admit that fresh identity; cached claims are an additional local constraint.
async fn team_member_session(
    state: &AppState,
    headers: &HeaderMap,
    team: &str,
) -> Result<(Principal, String), ApiError> {
    let (session, sid) = team_session(state, headers).await?;
    if state.current_identity.is_some() || state.team_git_targets.is_some() {
        let fresh = current_identity::current_principal(state, headers, false).await?;
        if let Some(targets) = state.team_git_targets.as_deref() {
            targets.member(team, &fresh)?;
        } else {
            team_workspaces(state)?.member(team, &fresh)?;
        }
        if state.access.is_some() {
            // Keep the checkout constraint, but never authorize downstream operations with cached groups.
            team_workspaces(state)?.member(team, &session)?;
            return Ok((fresh, sid));
        }
    }
    Ok((session, sid))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TeamTargetRequest {
    repository: String,
    default_branch: String,
}

fn team_target_precondition(headers: &HeaderMap) -> aster_core::Result<Option<u64>> {
    match (
        headers.get(header::IF_NONE_MATCH),
        headers.get(header::IF_MATCH),
    ) {
        (Some(absent), None) if absent == "*" => Ok(None),
        (None, Some(version)) => {
            let value = version
                .to_str()
                .map_err(|_| CoreError::Invalid("invalid target If-Match".into()))?;
            let digits = value
                .strip_prefix('"')
                .and_then(|value| value.strip_suffix('"'))
                .ok_or_else(|| {
                    CoreError::Invalid("target If-Match must be a quoted version".into())
                })?;
            let version = digits
                .parse::<u64>()
                .map_err(|_| CoreError::Invalid("invalid target version".into()))?;
            Ok(Some(version))
        }
        _ => Err(CoreError::Invalid(
            "target version precondition required".into(),
        )),
    }
}

async fn configure_team_target(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(team): Path<String>,
    Json(request): Json<TeamTargetRequest>,
) -> Result<Response, ApiError> {
    if let Some(targets) = &state.team_git_targets {
        let principal = current_identity::current_principal(&state, &headers, false).await?;
        targets.maintainer(&team, &principal)?;
        let expected = team_target_precondition(&headers)?;
        return Ok(Json(
            targets
                .configure(
                    &team,
                    &principal,
                    &request.repository,
                    &request.default_branch,
                    expected,
                )
                .await?,
        )
        .into_response());
    }
    let workspaces = team_workspaces(&state)?;
    let (session_principal, _) = team_session(&state, &headers).await?;
    let principal = if state.current_identity.is_some() {
        current_identity::current_principal(&state, &headers, false).await?
    } else {
        session_principal
    };
    workspaces.maintainer(&team, &principal)?;
    let expected = team_target_precondition(&headers)?;
    Ok(Json(workspaces.configure(
        &team,
        &request.repository,
        &request.default_branch,
        expected,
        &principal.subject,
    )?)
    .into_response())
}

async fn get_team_target(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(team): Path<String>,
) -> Result<Response, ApiError> {
    if let Some(targets) = &state.team_git_targets {
        let principal = current_identity::current_principal(&state, &headers, false).await?;
        return Ok(Json(targets.get(&team, &principal).await?).into_response());
    }
    let workspaces = team_workspaces(&state)?;
    let (principal, _) = team_member_session(&state, &headers, &team).await?;
    workspaces.member(&team, &principal)?;
    Ok(Json(
        workspaces
            .target(&team)?
            .ok_or_else(|| CoreError::NotFound("team notebook target not configured".into()))?,
    )
    .into_response())
}

fn personal_workspace(headers: &HeaderMap) -> aster_core::Result<bool> {
    match headers
        .get("x-aster-workspace")
        .and_then(|value| value.to_str().ok())
    {
        None | Some("session") => Ok(false),
        Some("personal") => Ok(true),
        _ => Err(CoreError::Invalid("invalid workspace selection".into())),
    }
}

async fn team_notebook_context(
    state: &AppState,
    headers: &HeaderMap,
    team: &str,
    id: &str,
) -> Result<(Principal, String), ApiError> {
    let personal = personal_workspace(headers)?;
    team_notebook_context_selected(state, headers, team, id, personal)
        .await
        .map(|(principal, key, _)| (principal, key))
        .map_err(Into::into)
}

pub(crate) async fn team_notebook_context_selected(
    state: &AppState,
    headers: &HeaderMap,
    team: &str,
    id: &str,
    personal: bool,
) -> aster_core::Result<(Principal, String, aster_core::Notebook)> {
    let workspaces = state
        .team_workspaces
        .as_deref()
        .ok_or_else(|| CoreError::NotFound("team notebooks are disabled".into()))?;
    let (principal, sid) = team_member_session(state, headers, team)
        .await
        .map_err(|error| error.0)?;
    authorize(&principal, aster_core::Action::ReadNotebook)?;
    let key = workspaces.notebook_context_key(team, &principal, &sid, personal, id)?;
    let store = workspaces.workspace(team, &principal, &sid, personal)?;
    let document = store.get(id).await?;
    Ok((principal, key, document))
}

async fn get_team_conversation(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path((team, id)): Path<(String, String)>,
) -> Result<Json<aster_core::Conversation>, ApiError> {
    let (principal, key) = team_notebook_context(&state, &headers, &team, &id).await?;
    let conversation = state.conversations.get(&principal.subject, &key).await?;
    ai_context::check_history(&state, &headers, &principal, &conversation).await?;
    Ok(Json(conversation))
}

async fn get_team_helper(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path((team, id)): Path<(String, String)>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let (principal, key) = team_notebook_context(&state, &headers, &team, &id).await?;
    let helper = ai::selected_helper_scoped(&state, &principal, &key).await?;
    Ok(Json(serde_json::json!({"helper": helper})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TeamHelperRequest {
    helper: String,
}

async fn put_team_helper(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path((team, id)): Path<(String, String)>,
    Json(request): Json<TeamHelperRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let (principal, key) = team_notebook_context(&state, &headers, &team, &id).await?;
    ai::choose_helper_scoped(&state, &headers, &principal, &key, &request.helper).await?;
    Ok(Json(serde_json::json!({"helper": request.helper})))
}

async fn get_team_notebook(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path((team, id)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let workspaces = team_workspaces(&state)?;
    let (principal, sid) = team_member_session(&state, &headers, &team).await?;
    authorize(&principal, aster_core::Action::ReadNotebook)?;
    let store = workspaces.workspace(&team, &principal, &sid, personal_workspace(&headers)?)?;
    let snapshot = store.snapshot(&id).await?;
    let mut response = Json(snapshot.notebook).into_response();
    response.headers_mut().insert(
        header::ETAG,
        format!("\"{}\"", snapshot.content_revision)
            .parse()
            .map_err(|_| CoreError::Storage("invalid blob OID header".into()))?,
    );
    Ok(response)
}

async fn list_team_recovery_sessions(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(team): Path<String>,
) -> Result<Json<Vec<serde_json::Value>>, ApiError> {
    let workspaces = team_workspaces(&state)?;
    let (principal, sid) = team_member_session(&state, &headers, &team).await?;
    authorize(&principal, aster_core::Action::ReadNotebook)?;
    let keys = workspaces.recoverable(&team, &principal, &sid)?;
    Ok(Json(
        keys.into_iter()
            .map(|key| serde_json::json!({"session_key": key}))
            .collect(),
    ))
}

async fn get_team_recovery_notebook(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path((team, key, id)): Path<(String, String, String)>,
) -> Result<Response, ApiError> {
    let workspaces = team_workspaces(&state)?;
    let (principal, _) = team_member_session(&state, &headers, &team).await?;
    authorize(&principal, aster_core::Action::ReadNotebook)?;
    let store = workspaces.recovery_workspace(&team, &principal, &key)?;
    let snapshot = store.snapshot(&id).await?;
    let mut response = Json(snapshot.notebook).into_response();
    response.headers_mut().insert(
        header::ETAG,
        format!("\"{}\"", snapshot.content_revision)
            .parse()
            .map_err(|_| CoreError::Storage("invalid blob OID header".into()))?,
    );
    Ok(response)
}

async fn sync_team_notebook(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path((team, id)): Path<(String, String)>,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let workspaces = team_workspaces(&state)?;
    let (principal, sid) = team_member_session(&state, &headers, &team).await?;
    authorize(&principal, aster_core::Action::WriteNotebook)?;
    workspaces.member(&team, &principal)?;
    if body != serde_json::json!({}) {
        return Err(
            CoreError::Invalid("Sync accepts no repository or branch override".into()).into(),
        );
    }
    let remote_revision = workspaces
        .sync_local_fixture(&team, &principal, &sid, personal_workspace(&headers)?, &id)
        .await?;
    Ok(Json(
        serde_json::json!({"status":"synced", "remote_revision":remote_revision}),
    ))
}

async fn save_team_notebook(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path((team, id)): Path<(String, String)>,
    Json(value): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let workspaces = team_workspaces(&state)?;
    let (principal, sid) = team_member_session(&state, &headers, &team).await?;
    authorize(&principal, aster_core::Action::WriteNotebook)?;
    workspaces.member(&team, &principal)?;
    let fields = value
        .as_object()
        .ok_or_else(|| CoreError::Invalid("notebook body must be an object".into()))?;
    if fields.keys().any(|field| {
        !matches!(
            field.as_str(),
            "id" | "title" | "cells" | "engine" | "context"
        )
    }) {
        return Err(CoreError::Invalid(
            "client workspace or repository fields are not accepted".into(),
        )
        .into());
    }
    let mut notebook: Notebook = serde_json::from_value(value)
        .map_err(|_| CoreError::Invalid("invalid notebook body".into()))?;
    notebook.id = id;
    let expected = notebook_precondition(&headers)?;
    let store = workspaces.workspace(&team, &principal, &sid, personal_workspace(&headers)?)?;
    if notebook.context.is_none() && matches!(expected, NotebookPrecondition::Blob(_)) {
        notebook.context = store.snapshot(&notebook.id).await?.notebook.context;
    }
    let saved = store
        .save_if(&notebook, &principal.subject, expected)
        .await?;
    Ok(Json(
        serde_json::json!({ "revision": saved.revision, "content_revision": saved.content_revision }),
    ))
}

async fn save_notebook(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(mut notebook): Json<Notebook>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let principal = principal(&state, &headers).await?;
    authorize(&principal, aster_core::Action::WriteNotebook)?;
    notebook.id = id;
    let expected = notebook_precondition(&headers)?;
    let saved = state
        .save_notebook_owned(&notebook, &principal.subject, expected)
        .await?;
    Ok(Json(serde_json::json!({
        "revision": saved.revision,
        "content_revision": saved.content_revision,
    })))
}

async fn assign_notebook_owner(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(request): Json<AssignNotebookOwner>,
) -> Result<StatusCode, ApiError> {
    let principal = principal(&state, &headers).await?;
    authorize(&principal, aster_core::Action::Administer)?;
    state
        .assign_notebook_owner(&id, &principal.subject, request)
        .await?;
    Ok(StatusCode::OK)
}

async fn list_unassigned_notebooks(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Json<Vec<serde_json::Value>>, ApiError> {
    let principal = principal(&state, &headers).await?;
    authorize(&principal, aster_core::Action::Administer)?;
    let source = state.notebooks.source_key();
    let mut result = Vec::new();
    for id in state.notebooks.list(&principal.subject).await? {
        if state.notebook_owners.record(&source, &id).await?.is_none() {
            let snapshot = state.notebook_snapshot(&id).await?;
            result.push(serde_json::json!({
                "id": id,
                "content_revision": snapshot.content_revision,
                "source": source,
            }));
        }
    }
    Ok(Json(result))
}

pub fn app(state: Arc<AppState>) -> Router {
    // gRPC, Connect and gRPC-Web all arrive on the same router, so the proto in
    // `proto/aster.proto` is the only endpoint declaration. Unknown paths still
    // fall through to a 404 from the Connect router.
    let base = state.config.base_path.clone();
    let rpc = api::router(Arc::clone(&state)).into_axum_service();
    let router = Router::new()
        .route("/", get(web::index))
        .route("/workspaces", get(web::workspace_index))
        .route("/workspaces/{workspace}", get(web::workspace_view))
        .route(
            "/workspaces/{workspace}/{checkout}/notebooks/{notebook}",
            get(web::workspace_notebook_view),
        )
        .route("/dev-login", get(web::dev_login))
        .route("/login", get(web::login))
        .route("/callback", get(web::callback))
        .route("/logout", get(web::logout))
        .route("/notebooks/{id}", get(web::notebook_view))
        .route("/catalog", get(web::catalog))
        .route("/catalog/physical", get(web::physical_catalog))
        .route("/catalog/inventory", get(web::catalog_inventory_page))
        .route("/contracts", get(web::contracts))
        .route(
            "/settings/llm",
            get(web::llm_settings).post(ai::put_config_form),
        )
        .route(
            "/settings/llm/{id}/delete",
            axum::routing::post(ai::remove_config_form),
        )
        .route("/api/llm", get(ai::list_configs))
        .route(
            "/api/llm/{id}",
            axum::routing::put(ai::put_config).delete(ai::remove_config),
        );
    let router = if state.access.is_some() {
        router.route("/admin", get(web::admin))
    } else {
        router
            .route("/api/admin/shared-models", get(shared_models::list_admin))
            .route(
                "/api/admin/shared-models/rekey",
                post(shared_models::reencrypt_admin),
            )
            .route(
                "/api/admin/shared-models/{id}",
                axum::routing::put(shared_models::put_admin).delete(shared_models::remove_admin),
            )
            .route(
                "/api/admin/shared-models/{id}/grants",
                get(shared_models::get_grants_admin).put(shared_models::replace_grants_admin),
            )
            .route(
                "/api/admin/shared-models/{id}/grants/events",
                get(shared_models::grant_events_admin),
            )
    };
    let router = router
        .route("/api/ai", post(ai::generate))
        .route(
            "/api/notebooks/{id}/helper",
            get(ai::get_notebook_helper).put(ai::put_notebook_helper),
        )
        .route("/catalog/{id}/{namespace}", get(web::catalog_namespace))
        .route("/catalog/{id}/{namespace}/{table}", get(web::catalog_table))
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/api/engines", get(list_engines))
        .route("/assets/{name}", get(web::asset))
        .route("/api/catalogs", get(list_catalogs))
        .route("/api/catalog/tree", get(catalog_tree))
        .route(
            "/api/catalog/detail",
            get(catalog_detail).post(catalog_preview),
        )
        .route(
            "/api/catalog/docs",
            get(catalog_docs).put(save_catalog_docs),
        )
        .route("/api/catalog/asset", get(catalog_asset))
        .route("/api/contracts", get(list_contracts))
        .route("/api/query", post(run_query))
        .route("/api/sql/complete", get(complete).post(complete_editor))
        .route("/api/audit", get(list_audit))
        .route("/api/state", get(get_state).put(put_state))
        .route("/api/notebooks", get(list_notebooks))
        .route("/api/notebooks/{id}", get(get_notebook).put(save_notebook))
        .route(
            "/api/teams/{team}/notebook-target",
            axum::routing::put(configure_team_target).get(get_team_target),
        )
        .route(
            "/api/teams/{team}/recovery/sessions",
            get(list_team_recovery_sessions),
        )
        .route(
            "/api/teams/{team}/recovery/sessions/{key}/notebooks/{id}",
            get(get_team_recovery_notebook),
        )
        .route(
            "/api/teams/{team}/notebooks/{id}",
            get(get_team_notebook).put(save_team_notebook),
        )
        .route(
            "/api/teams/{team}/notebooks/{id}/conversation",
            get(get_team_conversation),
        )
        .route(
            "/api/teams/{team}/notebooks/{id}/helper",
            get(get_team_helper).put(put_team_helper),
        )
        .route(
            "/api/teams/{team}/notebooks/{id}/sync",
            post(sync_team_notebook),
        )
        .route("/teams/{team}/notebooks/{id}", get(web::team_notebook_view))
        .route(
            "/api/admin/notebooks/unassigned",
            get(list_unassigned_notebooks),
        )
        .route(
            "/api/admin/notebooks/{id}/owner",
            axum::routing::put(assign_notebook_owner),
        )
        .route("/api/catalogs/{id}/namespaces", get(list_namespaces))
        .route(
            "/api/catalogs/{id}/namespaces/{namespace}/tables",
            get(list_tables),
        )
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(telemetry::http_span)
                .on_response(DefaultOnResponse::new().level(Level::INFO)),
        )
        .fallback_service(rpc);
    let router = if base.is_empty() {
        router
    } else {
        // `nest` matches `/aster` and `/aster/<rest>` but not the bare `/aster/`,
        // which is the form a browser asks for when the prefix is typed or linked
        // with a trailing slash. A gateway that forwards the prefix unchanged
        // cannot correct that, so answer the bare prefix and redirect to the one
        // the mounted router serves.
        let bare = format!("{base}/");
        let target = base.clone();
        Router::new()
            .nest(&base, router)
            .route(&bare, get(move || async move { Redirect::to(&target) }))
    };
    let router = if state.access.is_some() {
        router.layer(axum::middleware::from_fn(current_identity::request_scope))
    } else {
        router
    };
    router.with_state(state)
}

/// The public router with the request recorder attached. `run` and the tests
/// share it, so a scenario counts the same requests production counts.
pub fn app_recorded(state: Arc<AppState>) -> Router {
    app(Arc::clone(&state)).layer(axum::middleware::from_fn_with_state(
        Arc::clone(&state),
        telemetry::record,
    ))
}

/// Reads configuration from the environment, builds the state and serves until
/// SIGTERM or ctrl-c.
pub async fn run() -> anyhow::Result<()> {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--check-access-policy"))
    {
        let file = std::env::args_os()
            .nth(2)
            .ok_or_else(|| anyhow::anyhow!("access policy file required"))?;
        tokio::task::spawn_blocking(move || {
            let bytes = odcs_intake::read_regular(std::path::Path::new(&file), 1 << 20)?;
            access::parse(&bytes, None).map(|_| ())
        })
        .await??;
        println!("ACCESS_POLICY_OK");
        return Ok(());
    }
    let telemetry = telemetry::Telemetry::init("aster-server");

    let config = AppConfig::from_env()?;
    let bind = config.bind.clone();
    let state = build_state(config).await?;
    let app = app_recorded(Arc::clone(&state));

    // Metrics live on their own listener, next to the app rather than inside it.
    let metrics_bind =
        std::env::var("ASTER_METRICS_BIND").unwrap_or_else(|_| "0.0.0.0:9090".into());
    let metrics_listener = match metrics_bind.trim() {
        "" => None,
        _ => Some(tokio::net::TcpListener::bind(&metrics_bind).await?),
    };

    let listener = tokio::net::TcpListener::bind(&bind).await?;
    tracing::info!("aster-server listening on {bind}");
    match metrics_listener {
        Some(metrics_listener) => {
            tracing::info!("metrics listening on {metrics_bind}");
            let metrics_app = telemetry::metrics_router(Arc::clone(&state));
            tokio::select! {
                result = axum::serve(listener, app).with_graceful_shutdown(shutdown_signal()) => result?,
                result = axum::serve(metrics_listener, metrics_app).with_graceful_shutdown(shutdown_signal()) => result?,
            }
        }
        None => {
            axum::serve(listener, app)
                .with_graceful_shutdown(shutdown_signal())
                .await?;
        }
    }

    telemetry.shutdown();
    Ok(())
}

/// Kubernetes sends SIGTERM before killing a pod; drain instead of dying.
async fn shutdown_signal() {
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(error) => {
                tracing::warn!(%error, "cannot listen for SIGTERM");
                std::future::pending::<()>().await;
            }
        }
    };
    tokio::select! {
        _ = tokio::signal::ctrl_c() => tracing::info!("ctrl-c, shutting down"),
        _ = terminate => tracing::info!("SIGTERM, shutting down"),
    }
}

#[cfg(test)]
mod access_tests;
