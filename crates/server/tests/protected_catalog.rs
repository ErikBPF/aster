//! A protected catalog browses with the signed-in user's session token; an
//! unauthenticated browse is refused before the catalog falls back.

use std::sync::{atomic::AtomicUsize, atomic::Ordering, Arc, Mutex};

use aster_core::catalog::{ColumnLineage, LineagePeer, TableLineage};
use aster_core::*;
use aster_server::{app, AppState, Metrics};
use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
    Router,
};
use serde_json::Value;
use tower::ServiceExt;

/// A stand-in for a protected backend: it records the token it was handed and
/// refuses when there is none, exactly as the protected Polaris adapter does.
struct ProtectedCatalog {
    id: CatalogId,
    seen: Arc<Mutex<Vec<Option<String>>>>,
    calls: Arc<AtomicUsize>,
}

#[async_trait::async_trait]
impl Catalog for ProtectedCatalog {
    fn id(&self) -> &CatalogId {
        &self.id
    }
    fn kind(&self) -> &str {
        "polaris"
    }
    async fn health(&self) -> Health {
        Health::Healthy
    }
    async fn list_namespaces(&self) -> Result<Vec<Namespace>> {
        self.refuse_without_token(None)
    }
    async fn list_namespaces_as(&self, token: Option<&str>) -> Result<Vec<Namespace>> {
        self.refuse_without_token(token)
    }
    async fn list_tables(&self, _: &str) -> Result<Vec<TableRef>> {
        Err(CoreError::Unauthorized(
            "protected catalog requires a session token".into(),
        ))
    }
    async fn list_descriptors_qualified_as(
        &self,
        segments: &[String],
        token: Option<&str>,
    ) -> Result<Vec<TableDescriptor>> {
        self.refuse_without_token(token)?;
        assert_eq!(segments, ["sales"]);
        Ok(["orders", "summary", "other"]
            .into_iter()
            .map(|name| TableDescriptor {
                table: sales(name),
                schema_available: true,
                format: None,
                base_location: None,
            })
            .collect())
    }
    async fn table_schema_as(&self, table: &TableRef, token: Option<&str>) -> Result<TableSchema> {
        self.refuse_without_token(token)?;
        assert!(matches!(table.name.as_str(), "orders" | "summary"));
        Ok(TableSchema {
            table: table.clone(),
            columns: vec![ColumnSchema {
                name: if table.name == "orders" {
                    "status"
                } else {
                    "group"
                }
                .into(),
                data_type: "string".into(),
                nullable: false,
            }],
        })
    }
    async fn table_lineage(&self, table: &TableRef) -> Result<Option<TableLineage>> {
        let mut downstream = vec![LineagePeer {
            table: sales("hidden"),
            columns: vec![],
        }];
        if table.name == "orders" {
            downstream.push(LineagePeer {
                table: sales("summary"),
                columns: [
                    ("status", "group"),
                    ("private", "group"),
                    ("status", "removed"),
                ]
                .into_iter()
                .map(|(from, to)| ColumnLineage {
                    from: from.into(),
                    to: to.into(),
                })
                .collect(),
            });
        }
        Ok(Some(TableLineage {
            declared: true,
            upstream: vec![],
            downstream,
        }))
    }
    async fn table_schema(&self, _: &TableRef) -> Result<TableSchema> {
        Err(CoreError::Unauthorized(
            "protected catalog requires a session token".into(),
        ))
    }
}

fn sales(name: &str) -> TableRef {
    TableRef {
        namespace: "sales".into(),
        namespace_segments: vec!["sales".into()],
        name: name.into(),
    }
}

impl ProtectedCatalog {
    fn refuse_without_token(&self, token: Option<&str>) -> Result<Vec<Namespace>> {
        self.seen.lock().unwrap().push(token.map(str::to_string));
        let Some(token) = token.filter(|token| !token.is_empty()) else {
            return Err(CoreError::Unauthorized(
                "protected catalog requires a session token".into(),
            ));
        };
        let _ = token;
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(vec![Namespace {
            segments: vec!["sales".into()],
            name: "sales".into(),
        }])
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
fn fixture() -> (
    Router,
    Arc<Mutex<Vec<Option<String>>>>,
    Arc<AtomicUsize>,
    Arc<InMemorySessions>,
) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let calls = Arc::new(AtomicUsize::new(0));
    let mut catalogs = CatalogRegistry::new();
    catalogs.register(Arc::new(ProtectedCatalog {
        id: CatalogId::new("lake"),
        seen: seen.clone(),
        calls: calls.clone(),
    }));
    // An unprotected engine binding keeps the catalog's metadata visible; the
    // catalog's own `protected` flag is what selects the token passthrough.
    let bindings = vec![serde_json::from_value(serde_json::json!({
        "catalog": "lake", "engine": "shared", "native_catalog": "lake_sql", "policy": "unprotected"
    }))
    .unwrap()];
    let sessions = Arc::new(InMemorySessions::new(3600));
    let state = AppState {
        access: None,
        catalog_assets: None,
        skills: Arc::new(aster_core::skills::InMemorySkills::default()),
        mcp: None,
        personal_model_policy: Arc::new(aster_core::InMemoryPersonalModelPolicy::with_subjects(&[
            "alice",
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
                protected: true,
            }],
            catalog_bindings: bindings,
            default_engine: Some("shared".into()),
            default_catalog: Some("lake".into()),
        },
        engines: EngineRegistry::new(),
        catalogs,
        grants: Arc::new(InMemoryGrants::new()),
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
        shared_model_use_enabled: false,
        conversations: Arc::new(InMemoryConversations::default()),
        exchanges: Arc::new(InMemoryExchanges::default()),
        compiled_contracts: None,
        contracts: Arc::new(Vec::new()),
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
    (app(Arc::new(state)), seen, calls, sessions)
}

async fn browse(app: &Router, cookie: Option<&str>) -> (StatusCode, Value) {
    get(app, cookie, "/api/catalogs/lake/namespaces").await
}

async fn get(app: &Router, cookie: Option<&str>, path: &str) -> (StatusCode, Value) {
    let mut request = Request::builder().uri(path);
    if let Some(cookie) = cookie {
        request = request.header("cookie", cookie);
    } else {
        request = request
            .header("x-aster-subject", "alice")
            .header("x-aster-roles", "editor");
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

#[tokio::test]
async fn an_unauthenticated_request_to_a_protected_catalog_is_refused() {
    let (app, seen, calls, _) = fixture();
    let (status, _) = browse(&app, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "a refused browse must never reach the catalog"
    );
    assert!(
        seen.lock().unwrap().iter().all(Option::is_none),
        "no token must have been forwarded"
    );
}

#[tokio::test]
async fn a_protected_catalog_uses_the_session_token() {
    let (app, seen, calls, sessions) = fixture();
    let identity = Identity {
        subject: "alice".into(),
        roles: vec![Role::Editor],
        groups: vec![],
        user_uuid: None,
        display_name: None,
    };
    let record = sessions
        .create_verified_with_token(
            &identity,
            Some(EngineToken {
                value: "header.payload.signature".into(),
                expires_at: now() + 300,
            }),
            None,
            now(),
        )
        .await
        .unwrap();
    let (status, namespaces) = browse(&app, Some(&format!("aster_session={}", record.sid))).await;
    assert_eq!(status, StatusCode::OK, "{namespaces}");
    assert_eq!(namespaces[0]["name"], "sales");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        seen.lock().unwrap().last().cloned().flatten().as_deref(),
        Some("header.payload.signature")
    );
}

#[tokio::test]
async fn an_expired_session_token_is_not_forwarded_to_the_protected_catalog() {
    let (app, _, calls, sessions) = fixture();
    let identity = Identity {
        subject: "alice".into(),
        roles: vec![Role::Editor],
        groups: vec![],
        user_uuid: None,
        display_name: None,
    };
    let record = sessions
        .create_verified_with_token(
            &identity,
            Some(EngineToken {
                value: "expired.payload.signature".into(),
                expires_at: now() - 1,
            }),
            None,
            now(),
        )
        .await
        .unwrap();
    let (status, _) = browse(&app, Some(&format!("aster_session={}", record.sid))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn declared_lineage_requires_visible_peers_and_fields() {
    let (app, seen, _, sessions) = fixture();
    let path = "/api/catalog/detail?catalog=lake&namespace=sales&facet=lineage&table=";
    let orders = format!("{path}orders");
    assert_eq!(get(&app, None, &orders).await.0, StatusCode::FORBIDDEN);
    seen.lock().unwrap().clear();
    let identity = Identity {
        subject: "alice".into(),
        roles: vec![Role::Editor],
        groups: vec![],
        user_uuid: None,
        display_name: None,
    };
    let record = sessions
        .create_verified_with_token(
            &identity,
            Some(EngineToken {
                value: "caller".into(),
                expires_at: now() + 300,
            }),
            None,
            now(),
        )
        .await
        .unwrap();
    let cookie = format!("aster_session={}", record.sid);
    let (status, graph) = get(&app, Some(&cookie), &orders).await;
    assert_eq!(status, StatusCode::OK, "{graph}");
    assert_eq!(graph["provenance"], "declared");
    assert_eq!(
        graph["downstream"],
        serde_json::json!([{
            "namespace":"sales","namespaceSegments":["sales"],"table":"summary",
            "columns":[{"from":"status","to":"group"}],
        }])
    );
    assert!(seen
        .lock()
        .unwrap()
        .iter()
        .all(|value| value.as_deref() == Some("caller")));
    let (_, hidden) = get(&app, Some(&cookie), &format!("{path}other")).await;
    assert_eq!(hidden, serde_json::json!({"status":"unavailable"}));
}
