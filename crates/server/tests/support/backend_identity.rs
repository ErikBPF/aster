use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc, Mutex,
};

use aster_core::*;
use aster_server::{app, AppState, Metrics};
use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
    Router,
};
use serde_json::{json, Value};
use tower::ServiceExt;

pub(super) struct CountingEngine {
    pub(super) info: EngineInfo,
    pub(super) calls: Arc<AtomicUsize>,
    pub(super) identity: Arc<Mutex<Option<EngineIdentity>>>,
}

impl CountingEngine {
    pub(super) fn new(id: &str, calls: Arc<AtomicUsize>) -> Self {
        Self {
            info: EngineInfo {
                id: EngineId::new(id),
                kind: "mock".into(),
                endpoint: "local".into(),
                routing_group: None,
            },
            calls,
            identity: Default::default(),
        }
    }
}

#[async_trait::async_trait]
impl QueryEngine for CountingEngine {
    fn info(&self) -> &EngineInfo {
        &self.info
    }
    async fn health(&self) -> Health {
        Health::Healthy
    }
    async fn execute(&self, _: QueryRequest) -> Result<QueryResult> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(QueryResult {
            columns: vec![],
            rows: vec![vec![json!(1)]],
            truncated: false,
        })
    }
    async fn execute_as_verified(
        &self,
        _: QueryRequest,
        identity: &EngineIdentity,
    ) -> Result<QueryResult> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        *self.identity.lock().unwrap() = Some(identity.clone());
        Ok(QueryResult {
            columns: vec![],
            rows: vec![vec![json!(identity.subject)]],
            truncated: false,
        })
    }
}

pub(super) struct CountingCatalog {
    pub(super) id: CatalogId,
    pub(super) calls: Arc<AtomicUsize>,
}

#[async_trait::async_trait]
impl Catalog for CountingCatalog {
    fn id(&self) -> &CatalogId {
        &self.id
    }
    fn kind(&self) -> &str {
        "mock"
    }
    async fn health(&self) -> Health {
        Health::Healthy
    }
    async fn list_namespaces(&self) -> Result<Vec<Namespace>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(vec![Namespace {
            segments: Vec::new(),
            name: "secret_schema".into(),
        }])
    }
    async fn list_tables(&self, _: &str) -> Result<Vec<TableRef>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(vec![TableRef {
            namespace_segments: Vec::new(),
            namespace: "secret_schema".into(),
            name: "secret_table".into(),
        }])
    }
    async fn table_schema(&self, table: &TableRef) -> Result<TableSchema> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(TableSchema {
            table: table.clone(),
            columns: vec![],
        })
    }
}

struct NoNotebooks;

#[async_trait::async_trait]
impl NotebookStore for NoNotebooks {
    async fn get(&self, _: &str) -> Result<Notebook> {
        unreachable!()
    }
    async fn list(&self, _: &str) -> Result<Vec<String>> {
        unreachable!()
    }
    async fn save(&self, _: &Notebook, _: &str) -> Result<String> {
        unreachable!()
    }
}

#[allow(clippy::type_complexity)]
pub(super) fn fixture_with_sessions(
    policy: &str,
    configure: impl FnOnce(&mut AppState),
) -> (
    Router,
    Arc<AtomicUsize>,
    Arc<AtomicUsize>,
    Arc<InMemorySessions>,
    Arc<Mutex<Option<EngineIdentity>>>,
) {
    let engine_calls = Arc::new(AtomicUsize::new(0));
    let catalog_calls = Arc::new(AtomicUsize::new(0));
    let handoff = Arc::new(Mutex::new(None));
    let mut engines = EngineRegistry::new();
    engines.register(Arc::new(CountingEngine {
        identity: handoff.clone(),
        ..CountingEngine::new("shared", engine_calls.clone())
    }));
    let mut catalogs = CatalogRegistry::new();
    catalogs.register(Arc::new(CountingCatalog {
        id: CatalogId::new("lake"),
        calls: catalog_calls.clone(),
    }));
    let grants = Arc::new(InMemoryGrants::new());
    grants.grant("alice", "shared");
    grants.grant("bob", "shared");
    let bindings = if policy == "none" {
        vec![]
    } else {
        vec![serde_json::from_value(json!({
            "catalog": "lake", "engine": "shared", "native_catalog": "lake_sql", "policy": policy
        }))
        .unwrap()]
    };
    let sessions = Arc::new(InMemorySessions::new(3600));
    let mut state = AppState {
        catalog_assets: None,
        skills: Arc::new(aster_core::skills::InMemorySkills::default()),
        mcp: None,
        personal_model_policy: Arc::new(aster_core::InMemoryPersonalModelPolicy::with_subjects(&[
            "alice", "bob", "admin", "viewer", "editor", "carol",
        ])),
        personal_model_destinations: None,
        personal_models_enabled: true,
        config: AppConfig {
            bind: String::new(),
            base_path: String::new(),
            engines: vec![EngineConfig {
                id: "shared".into(),
                kind: "mock".into(),
                endpoint: "local".into(),
                routing_group: None,
                delegation: None,
                credential: None,
            }],
            catalogs: vec![CatalogConfig {
                id: "lake".into(),
                kind: "mock".into(),
                endpoint: "local".into(),
                catalog: None,
                token: None,
                credential: None,
                protected: false,
            }],
            catalog_bindings: bindings,
            default_engine: Some("shared".into()),
            default_catalog: Some("lake".into()),
        },
        engines,
        catalogs,
        grants,
        audit: Arc::new(InMemoryAudit::new()),
        notebooks: Arc::new(NoNotebooks),
        notebook_owners: Arc::new(InMemoryNotebookOwners::default()),
        notebook_write: Arc::new(tokio::sync::Mutex::new(())),
        team_workspaces: None,
        durable_workspaces: None,
        team_git_targets: None,
        llm: Arc::new(InMemoryLlm::new()),
        shared_models: None,
        current_identity: None,
        access: None,
        shared_model_use_enabled: false,
        conversations: Arc::new(InMemoryConversations::default()),
        exchanges: Arc::new(InMemoryExchanges::default()),
        compiled_contracts: None,
        contracts: Arc::new(if policy == "none" {
            vec![DataContract::parse(
                "private",
                "name: secret_orders\ndescription: private rows\n",
            )
            .unwrap()]
        } else {
            vec![]
        }),
        http: reqwest::Client::new(),
        sessions: sessions.clone(),
        handshakes: Arc::new(InMemoryHandshakes::new(300)),
        session_ttl_seconds: 3600,
        user_state: Arc::new(InMemoryUserState::new()),
        secrets: Arc::new(InMemorySecrets::new()),
        identity: None,
        dev_login: true,
        metrics: Arc::new(Metrics::new()),
    };
    configure(&mut state);
    (
        app(Arc::new(state)),
        engine_calls,
        catalog_calls,
        sessions,
        handoff,
    )
}

pub(super) async fn send(
    app: &Router,
    request: axum::http::request::Builder,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut request = request.uri(path);
    if body.is_some() {
        request = request
            .method(if path == "/api/state" { "PUT" } else { "POST" })
            .header("content-type", "application/json");
        if path.starts_with("/aster.v1.Aster/") {
            request = request.header("connect-protocol-version", "1");
        }
    }
    let response = app
        .clone()
        .oneshot(
            request
                .body(Body::from(body.map(|v| v.to_string()).unwrap_or_default()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

pub(super) async fn managed_call(
    app: &Router,
    sid: &str,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .header("cookie", format!("aster_session={sid}"))
        .header("x-aster-roles", "admin");
    send(app, request, path, body).await
}
