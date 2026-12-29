use aster_core::*;
use aster_server::{app, AppState, Metrics};
use axum::{
    body::{to_bytes, Body},
    http::{HeaderMap, Request},
    routing::post,
    Json, Router,
};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

struct Notebooks;
#[async_trait::async_trait]
impl NotebookStore for Notebooks {
    async fn get(&self, id: &str) -> Result<Notebook> {
        if !["sales", "other"].contains(&id) {
            return Err(CoreError::NotFound("notebook".into()));
        }
        Ok(Notebook {
            context: None,
            id: id.into(),
            title: id.into(),
            engine: None,
            cells: vec![],
        })
    }
    async fn list(&self, _: &str) -> Result<Vec<String>> {
        Ok(vec!["sales".into(), "other".into()])
    }
    async fn save(&self, _: &Notebook, _: &str) -> Result<String> {
        unreachable!()
    }
    async fn snapshot(&self, id: &str) -> Result<NotebookSnapshot> {
        Ok(NotebookSnapshot {
            notebook: self.get(id).await?,
            content_revision: "fixture".into(),
        })
    }
}

async fn setup() -> (Router, Arc<Mutex<Vec<Value>>>, tokio::task::JoinHandle<()>) {
    setup_store(Arc::new(InMemoryConversations::default())).await
}

async fn setup_store(
    store: Arc<dyn ConversationStore>,
) -> (Router, Arc<Mutex<Vec<Value>>>, tokio::task::JoinHandle<()>) {
    setup_with(store, CatalogRegistry::new(), vec![]).await
}

async fn setup_with(
    store: Arc<dyn ConversationStore>,
    catalogs: CatalogRegistry,
    contracts: Vec<DataContract>,
) -> (Router, Arc<Mutex<Vec<Value>>>, tokio::task::JoinHandle<()>) {
    let (state, seen, task) = fixture(store, catalogs, contracts).await;
    (app(Arc::new(state)), seen, task)
}

async fn fixture(
    store: Arc<dyn ConversationStore>,
    catalogs: CatalogRegistry,
    contracts: Vec<DataContract>,
) -> (
    AppState,
    Arc<Mutex<Vec<Value>>>,
    tokio::task::JoinHandle<()>,
) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let captured = seen.clone();
    let mock = Router::new().route(
        "/v1/chat/completions",
        post(move |headers: HeaderMap, Json(body): Json<Value>| {
            let seen = captured.clone();
            async move {
                assert!(headers.get("x-opencode-session").is_some());
                assert!(headers.get("cookie").is_none());
                let mut record = body.clone();
                record["_session"] = json!(headers["x-opencode-session"].to_str().unwrap());
                seen.lock().unwrap().push(record);
                if body["messages"].as_array().unwrap().last().unwrap()["content"]
                    .as_str()
                    .unwrap()
                    .contains("fail-upstream")
                {
                    return (
                        axum::http::StatusCode::BAD_GATEWAY,
                        Json(json!({"error":"failed"})),
                    );
                }
                if body["messages"].as_array().unwrap().last().unwrap()["content"]
                    == "oversized-reply"
                {
                    return (
                        axum::http::StatusCode::OK,
                        Json(json!({"choices":[{"message":{"content":"x".repeat(32769)}}]})),
                    );
                }
                (
                    axum::http::StatusCode::OK,
                    Json(json!({"choices":[{"message":{"content":"Use SELECT 42 AS answer."}}]})),
                )
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move { axum::serve(listener, mock).await.unwrap() });
    let llm = Arc::new(InMemoryLlm::new());
    llm.put(LlmConfig {
        subject: "alice".into(),
        id: "go".into(),
        base_url: endpoint,
        model: "test".into(),
        api_key: "fake".into(),
    })
    .await
    .unwrap();
    let owners = Arc::new(InMemoryNotebookOwners::default());
    for id in ["sales", "other"] {
        owners
            .change(NotebookOwnerChange {
                source: "unconfigured".into(),
                id: id.into(),
                expected_owner: None,
                owner: "alice".into(),
                source_blob: "fixture".into(),
                actor: "alice".into(),
                reason: None,
            })
            .await
            .unwrap();
    }
    let state = AppState {
        catalog_assets: None,
        skills: Arc::new(aster_core::skills::InMemorySkills::default()),
        mcp: None,
        personal_model_policy: Arc::new(aster_core::InMemoryPersonalModelPolicy::with_subjects(&[
            "alice", "bob", "admin", "viewer", "editor", "carol",
        ])),
        personal_model_destinations: None,
        personal_models_enabled: true,
        conversations: store,
        exchanges: Arc::new(InMemoryExchanges::default()),
        config: AppConfig {
            bind: "".into(),
            base_path: String::new(),
            engines: vec![],
            catalogs: vec![],
            catalog_bindings: vec![CatalogBindingConfig {
                catalog: "polaris".into(),
                engine: "fixture".into(),
                native_catalog: "polaris".into(),
                policy: BindingPolicy::Unprotected,
            }],
            default_engine: None,
            default_catalog: None,
        },
        engines: EngineRegistry::new(),
        catalogs,
        grants: Arc::new(InMemoryGrants::new()),
        audit: Arc::new(InMemoryAudit::new()),
        notebooks: Arc::new(Notebooks),
        notebook_owners: owners,
        notebook_write: Arc::new(tokio::sync::Mutex::new(())),
        team_workspaces: None,
        durable_workspaces: None,
        team_git_targets: None,
        llm,
        shared_models: None,
        current_identity: None,
        access: None,
        shared_model_use_enabled: false,
        compiled_contracts: None,
        contracts: Arc::new(contracts),
        http: reqwest::Client::new(),
        sessions: Arc::new(InMemorySessions::new(3600)),
        handshakes: Arc::new(InMemoryHandshakes::new(300)),
        session_ttl_seconds: 3600,
        user_state: Arc::new(InMemoryUserState::new()),
        secrets: Arc::new(InMemorySecrets::new()),
        identity: None,
        dev_login: true,
        metrics: Arc::new(Metrics::new()),
    };
    (state, seen, task)
}
async fn rpc(app: &Router, method: &str, who: &str, role: &str, body: Value) -> (u16, Value) {
    let mut req = Request::builder()
        .method("POST")
        .uri(format!("/aster.v1.Aster/{method}"))
        .header("content-type", "application/json")
        .header("connect-protocol-version", "1")
        .header("x-opencode-session", "forged-browser-session");
    if !who.is_empty() {
        req = req.header("cookie", format!("aster_subject={who}; aster_roles={role}"));
    }
    let response = app
        .clone()
        .oneshot(req.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = response.status().as_u16();
    let bytes = to_bytes(response.into_body(), 1_000_000).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}
#[tokio::test]
async fn conversation_limits_preserve_history() {
    let (app, _, task) = setup().await;
    let send = |prompt: &str, revision: &str| json!({"notebook":"sales","helper":"go","prompt":prompt,"expectedRevision":revision});
    let (status, saved) = rpc(&app, "SendMessage", "alice", "editor", send("first", "0")).await;
    assert_eq!(status, 200);
    for prompt in ["x".repeat(8193), "oversized-reply".into()] {
        assert_eq!(
            rpc(&app, "SendMessage", "alice", "editor", send(&prompt, "1"))
                .await
                .0,
            400
        );
        let (status, history) = rpc(
            &app,
            "GetConversation",
            "alice",
            "editor",
            json!({"notebook":"sales"}),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(history["messages"], saved["messages"]);
        assert_eq!(history["revision"], "1");
    }
    task.abort();

    // Fill the actual store to each boundary, then reject a whole extra exchange.
    let store = InMemoryConversations::default();
    for (notebook, turns, bytes) in [("count", 100, 1), ("bytes", 16, 8192)] {
        let message = |role: &str| ChatMessage {
            role: role.into(),
            content: "x".repeat(bytes),
            helper: "go".into(),
            mcp_connections: vec![],
            skill_dependencies: None,
            contract_dependencies: None,
            catalog_dependencies: None,
        };
        for revision in 0..turns {
            store
                .append(
                    "alice",
                    notebook,
                    revision,
                    message("user"),
                    message("assistant"),
                )
                .await
                .unwrap();
        }
        let before = store.get("alice", notebook).await.unwrap();
        let error = store
            .append(
                "alice",
                notebook,
                turns,
                message("user"),
                message("assistant"),
            )
            .await
            .unwrap_err();
        assert!(matches!(error, CoreError::Invalid(_)));
        let after = store.get("alice", notebook).await.unwrap();
        assert_eq!(json!(before), json!(after));
    }
}

#[tokio::test]
async fn personal_revocation_blocks_saved_turn_but_preserves_owner_cleanup() {
    let (state, seen, task) = fixture(
        Arc::new(InMemoryConversations::default()),
        CatalogRegistry::new(),
        vec![],
    )
    .await;
    let registry = state.llm.clone();
    let url = registry.get("alice", "go").await.unwrap().unwrap().base_url;
    let app = app(Arc::new(state));
    let registration =
        |id: &str| json!({"id":id,"baseUrl":url,"model":"private","token":"fixture-token"});
    let (status, saved) = rpc(
        &app,
        "PutPersonalModel",
        "alice",
        "editor",
        registration("mine"),
    )
    .await;
    assert_eq!(status, 200, "{saved}");
    let send = |revision: &str| json!({"notebook":"sales","helper":saved["ref"],"prompt":"review","expectedRevision":revision});
    assert_eq!(
        rpc(&app, "SendMessage", "alice", "editor", send("0"))
            .await
            .0,
        200
    );
    assert_eq!(seen.lock().unwrap().len(), 1);
    let (status, policy) = rpc(
        &app,
        "PutPersonalModelPolicy",
        "admin",
        "admin",
        json!({"expectedRevision":"0","subjects":[]}),
    )
    .await;
    assert_eq!(status, 200, "{policy}");
    for id in ["mine", "another"] {
        assert_eq!(
            rpc(
                &app,
                "PutPersonalModel",
                "alice",
                "editor",
                registration(id)
            )
            .await
            .0,
            403
        );
    }
    assert_eq!(
        rpc(&app, "SendMessage", "alice", "editor", send("1"))
            .await
            .0,
        403
    );
    assert_eq!(seen.lock().unwrap().len(), 1);
    assert!(registry.get("alice", "mine").await.unwrap().is_some());
    assert_eq!(
        rpc(
            &app,
            "DeletePersonalModel",
            "alice",
            "editor",
            json!({"id":"mine"})
        )
        .await
        .0,
        200
    );
    assert!(registry.get("alice", "mine").await.unwrap().is_none());
    task.abort();
}

#[tokio::test]
async fn conversations_isolate_owner_and_notebook() {
    let (app, _, task) = setup().await;
    let (status, turn) = rpc(&app, "SendMessage", "alice", "editor",
        json!({"notebook":"sales","helper":"go","prompt":"Remember revenue","expectedRevision":"0"})).await;
    assert_eq!(status, 200, "{turn}");
    assert_eq!(turn["messages"].as_array().unwrap().len(), 2);
    for (who, notebook) in [("bob", "sales"), ("alice", "other")] {
        let (status, other) = rpc(
            &app,
            "GetConversation",
            who,
            "editor",
            json!({"notebook":notebook}),
        )
        .await;
        assert_eq!(status, if who == "bob" { 403 } else { 200 });
        assert!(other
            .get("messages")
            .is_none_or(|m| m.as_array().unwrap().is_empty()));
    }
    task.abort();
}

#[tokio::test]
async fn notebook_history_is_local_and_upstream_attempts_are_isolated() {
    let (app, seen, task) = setup().await;
    let (status, first) = rpc(
        &app,
        "SendMessage",
        "alice",
        "editor",
        json!({"notebook":"sales","helper":"go","prompt":"Remember this","expectedRevision":"0"}),
    )
    .await;
    assert_eq!(status, 200, "{first}");
    let (status, next) = rpc(&app,"SendMessage","alice","editor",
        json!({"notebook":"sales","session":first["id"],"helper":"go","prompt":"Continue","expectedRevision":"1"})).await;
    assert_eq!(status, 200, "{next}");
    assert_eq!(next["id"], first["id"]);
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[1]["messages"][1]["content"], "Remember this");
    assert_eq!(seen[1]["messages"][2]["role"], "assistant");
    assert_ne!(seen[0]["_session"], seen[1]["_session"]);
    for request in seen.iter() {
        assert_ne!(request["_session"], "forged-browser-session");
        assert_ne!(request["_session"], first["id"]);
    }
    task.abort();
}

#[tokio::test]
async fn conversations_replay_private_history_and_reject_failed_or_stale_turns() {
    let (app, seen, task) = setup().await;
    let (status, first) = rpc(
        &app,
        "GetConversation",
        "alice",
        "editor",
        json!({"notebook":"sales"}),
    )
    .await;
    assert_eq!(status, 200, "{first}");
    let send = |prompt: &str, revision: &str| json!({"notebook":"sales","helper":"go","prompt":prompt,"expectedRevision":revision});
    let (status, turn) = rpc(
        &app,
        "SendMessage",
        "alice",
        "editor",
        send("Remember revenue", "0"),
    )
    .await;
    assert_eq!(status, 200, "{turn}");
    assert_eq!(turn["messages"].as_array().unwrap().len(), 2);
    let (status, next) = rpc(
        &app,
        "SendMessage",
        "alice",
        "editor",
        send("Explain that query", "1"),
    )
    .await;
    assert_eq!(status, 200, "{next}");
    assert_eq!(next["messages"].as_array().unwrap().len(), 4);
    {
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert_ne!(seen[0]["_session"], seen[1]["_session"]);
        assert_ne!(seen[0]["_session"], "forged-browser-session");
        assert_ne!(seen[1]["_session"], "forged-browser-session");
        assert_eq!(
            next["id"], first["id"],
            "local conversation identity stays stable"
        );
        let messages = seen[1]["messages"].as_array().unwrap();
        assert!(messages.iter().any(|m| m["content"] == "Remember revenue"));
        assert!(messages
            .iter()
            .any(|m| m["role"] == "assistant" && m["content"] == "Use SELECT 42 AS answer."));
    }
    let (status, _) = rpc(&app, "SendMessage", "alice", "editor", send("stale", "0")).await;
    assert_eq!(status, 409);
    let count = seen.lock().unwrap().len();
    assert_eq!(
        rpc(&app, "SendMessage", "alice", "viewer", send("no", "2"))
            .await
            .0,
        403
    );
    assert_eq!(
        rpc(&app, "GetConversation", "", "", json!({"notebook":"sales"}))
            .await
            .0,
        401
    );
    assert_eq!(seen.lock().unwrap().len(), count);
    assert_eq!(
        rpc(
            &app,
            "SendMessage",
            "alice",
            "editor",
            send("fail-upstream", "2")
        )
        .await
        .0,
        500
    );
    let (_, history) = rpc(
        &app,
        "GetConversation",
        "alice",
        "editor",
        json!({"notebook":"sales"}),
    )
    .await;
    assert_eq!(history["messages"].as_array().unwrap().len(), 4);
    assert_eq!(history["id"], first["id"]);
    task.abort();
}

struct FailAppend(InMemoryConversations);
#[async_trait::async_trait]
impl ConversationStore for FailAppend {
    async fn get(&self, subject: &str, notebook: &str) -> Result<Conversation> {
        self.0.get(subject, notebook).await
    }
    async fn append(
        &self,
        _: &str,
        _: &str,
        _: i64,
        _: ChatMessage,
        _: ChatMessage,
    ) -> Result<Conversation> {
        Err(CoreError::Storage("injected unavailable database".into()))
    }
}
#[tokio::test]
async fn failed_storage_and_oversized_turns_never_report_a_saved_exchange() {
    let (app, seen, task) =
        setup_store(Arc::new(FailAppend(InMemoryConversations::default()))).await;
    let send = |prompt: String| json!({"notebook":"sales","helper":"go","prompt":prompt,"expectedRevision":"0"});
    assert_eq!(
        rpc(
            &app,
            "SendMessage",
            "alice",
            "editor",
            send("x".repeat(8193))
        )
        .await
        .0,
        400
    );
    assert!(seen.lock().unwrap().is_empty());
    assert_eq!(
        rpc(
            &app,
            "SendMessage",
            "alice",
            "editor",
            send("oversized-reply".into())
        )
        .await
        .0,
        400
    );
    assert_eq!(
        rpc(
            &app,
            "SendMessage",
            "alice",
            "editor",
            send("valid question".into())
        )
        .await
        .0,
        500
    );
    let (_, history) = rpc(
        &app,
        "GetConversation",
        "alice",
        "editor",
        json!({"notebook":"sales"}),
    )
    .await;
    assert!(history
        .get("messages")
        .is_none_or(|m| m.as_array().unwrap().is_empty()));
    task.abort();
}

struct OrdersCatalog {
    id: CatalogId,
}

#[async_trait::async_trait]
impl Catalog for OrdersCatalog {
    fn metadata_read_bytes(&self) -> Option<usize> {
        Some(0)
    }
    fn id(&self) -> &CatalogId {
        &self.id
    }
    fn kind(&self) -> &str {
        "stub"
    }
    async fn health(&self) -> Health {
        Health::Healthy
    }
    async fn list_namespaces(&self) -> Result<Vec<Namespace>> {
        Ok(vec![Namespace {
            segments: Vec::new(),
            name: "sales".into(),
        }])
    }
    async fn list_tables(&self, _namespace: &str) -> Result<Vec<TableRef>> {
        Ok(vec![TableRef {
            namespace_segments: Vec::new(),
            namespace: "sales".into(),
            name: "orders".into(),
        }])
    }
    async fn table_schema(&self, table: &TableRef) -> Result<TableSchema> {
        if table.name != "orders" || table.namespace != "sales" {
            return Err(CoreError::NotFound("unknown table".into()));
        }
        Ok(TableSchema {
            table: table.clone(),
            columns: vec![
                ColumnSchema {
                    name: "order_id".into(),
                    data_type: "bigint".into(),
                    nullable: false,
                },
                ColumnSchema {
                    name: "total".into(),
                    data_type: "decimal(12,2)".into(),
                    nullable: false,
                },
            ],
        })
    }
}

async fn orders_fixture() -> (Router, Arc<Mutex<Vec<Value>>>, tokio::task::JoinHandle<()>) {
    let mut catalogs = CatalogRegistry::new();
    catalogs.register(Arc::new(OrdersCatalog {
        id: CatalogId::new("polaris"),
    }));
    let contract = DataContract::parse(
        "orders.odcs.yaml",
        r#"name: orders
description: one row per order
owner: data-team
schema:
  - name: orders
    properties:
      - name: order_id
        logicalType: bigint
        required: true
      - name: total
        logicalType: decimal(12,2)
        semanticType: measure
"#,
    )
    .unwrap();
    setup_with(
        Arc::new(InMemoryConversations::default()),
        catalogs,
        vec![contract],
    )
    .await
}

#[tokio::test]
async fn cell_context_includes_sql_without_implicit_contract_material() {
    let (app, seen, task) = orders_fixture().await;
    let sql = "SELECT order_id FROM orders";
    let (status, turn) = rpc(&app,"SendMessage","alice","editor",
        json!({"notebook":"sales","cell":"q1","helper":"go","prompt":"Explain orders","context":sql,"expectedRevision":"0"})).await;
    assert_eq!(status, 200, "{turn}");
    let seen = seen.lock().unwrap();
    let messages = &seen[0]["messages"];
    assert!(messages[1]["content"].as_str().unwrap().contains(sql));
    let system = messages[0]["content"].as_str().unwrap();
    assert!(system.contains("catalog table sales.orders"));
    assert!(system.contains("total decimal(12,2)"));
    assert!(!system.contains("one row per order"));
    assert!(!system.contains("cubes:") && !system.contains("measures:"));
    task.abort();
}

/// The reference material the question earns is retrieval-scoped: it names the
/// table, carries only the admitted catalog's live schema, and
/// stays out of an unrelated turn.
#[tokio::test]
async fn chat_grounding_carries_admitted_schema_without_unadmitted_contracts() {
    let (app, seen, task) = orders_fixture().await;
    let (status, turn) = rpc(
        &app,
        "SendMessage",
        "alice",
        "editor",
        json!({"notebook":"sales","helper":"go","prompt":"How is revenue from orders shaped?","expectedRevision":"0"}),
    )
    .await;
    assert_eq!(status, 200, "{turn}");
    {
        let seen = seen.lock().unwrap();
        let system = seen[0]["messages"][0]["content"].as_str().unwrap();
        assert!(system.contains("total decimal(12,2)"), "{system}");
        assert!(system.contains("catalog table sales.orders"), "{system}");
        assert!(!system.contains("one row per order"), "{system}");
        assert!(!system.contains("cubes:"), "{system}");
        assert!(!system.contains("measures:"), "{system}");
    }
    let (status, turn) = rpc(
        &app,
        "SendMessage",
        "alice",
        "editor",
        json!({"notebook":"sales","helper":"go","prompt":"hello there","expectedRevision":"1"}),
    )
    .await;
    assert_eq!(status, 200, "{turn}");
    {
        let seen = seen.lock().unwrap();
        let system = seen[1]["messages"][0]["content"].as_str().unwrap();
        assert!(!system.contains("catalog table"), "{system}");
        assert!(!system.contains("cubes:"), "{system}");
    }
    task.abort();
}

/// A cell conversation is stored under its own key: it neither reads nor
/// writes the notebook conversation or another cell's.
#[tokio::test]
async fn cell_conversations_are_scoped_to_their_cell() {
    let (app, seen, task) = setup().await;
    let (status, turn) = rpc(
        &app,
        "SendMessage",
        "alice",
        "editor",
        json!({"notebook":"sales","helper":"go","prompt":"quarterly revenue","expectedRevision":"0"}),
    )
    .await;
    assert_eq!(status, 200, "{turn}");
    let (status, other) = rpc(&app, "SendMessage", "alice", "editor",
        json!({"notebook":"sales","cell":"q2","helper":"go","prompt":"sandwich recipe","expectedRevision":"0"})).await;
    assert_eq!(status, 200, "{other}");
    let (status, cell) = rpc(
        &app,
        "GetConversation",
        "alice",
        "editor",
        json!({"notebook":"sales","cell":"q1"}),
    )
    .await;
    assert_eq!(status, 200, "{cell}");
    assert_eq!(cell["messages"].as_array().map_or(0, Vec::len), 0, "{cell}");
    let (status, turn) = rpc(
        &app,
        "SendMessage",
        "alice",
        "editor",
        json!({"notebook":"sales","cell":"q1","helper":"go","prompt":"which orders?","context":"SELECT orderkey FROM orders","expectedRevision":"0"}),
    )
    .await;
    assert_eq!(status, 200, "{turn}");
    assert_eq!(turn["revision"], "1", "{turn}");
    let (status, notebook) = rpc(
        &app,
        "GetConversation",
        "alice",
        "editor",
        json!({"notebook":"sales"}),
    )
    .await;
    assert_eq!(status, 200, "{notebook}");
    assert!(
        !serde_json::to_string(&notebook)
            .unwrap()
            .contains("which orders?"),
        "{notebook}"
    );
    let (status, other) = rpc(
        &app,
        "GetConversation",
        "alice",
        "editor",
        json!({"notebook":"sales","cell":"q2"}),
    )
    .await;
    assert_eq!(status, 200, "{other}");
    assert_eq!(
        other["messages"].as_array().map_or(0, Vec::len),
        2,
        "{other}"
    );
    assert!(other.to_string().contains("sandwich recipe"));
    assert!(!other.to_string().contains("which orders?"));
    assert!(notebook.to_string().contains("quarterly revenue"));
    let (status, saved) = rpc(
        &app,
        "GetConversation",
        "alice",
        "editor",
        json!({"notebook":"sales","cell":"q1"}),
    )
    .await;
    assert_eq!(status, 200, "{saved}");
    assert_eq!(saved["messages"], turn["messages"]);
    assert_eq!(saved["messages"].as_array().unwrap().len(), 2);
    {
        let seen = seen.lock().unwrap();
        let request = serde_json::to_string(&seen[2]).unwrap();
        assert!(request.contains("which orders?"), "{request}");
        assert!(!request.contains("sandwich recipe"), "{request}");
        assert!(!request.contains("quarterly revenue"), "{request}");
    }
    task.abort();
}

#[tokio::test]
async fn oversized_cell_prompt_never_creates_an_exchange() {
    let (app, seen, task) = setup().await;
    let (status, _) = rpc(&app, "SendMessage", "alice", "editor",
        json!({"notebook":"sales","cell":"q1","helper":"go","prompt":"x".repeat(8193),"expectedRevision":"0"})).await;
    assert_eq!(status, 400);
    assert!(seen.lock().unwrap().is_empty());
    let (status, saved) = rpc(
        &app,
        "GetConversation",
        "alice",
        "editor",
        json!({"notebook":"sales","cell":"q1"}),
    )
    .await;
    assert_eq!(status, 200);
    assert!(saved["messages"].as_array().is_none_or(Vec::is_empty));
    task.abort();
}

#[tokio::test]
async fn skill_versions_remain_pinned_until_explicit_upgrade() {
    let (app, seen, task) = setup().await;
    let (status, skill) = rpc(
        &app,
        "PutSkill",
        "alice",
        "editor",
        json!({
            "title":"sql-review", "instructions":"SKILL_VERSION_ONE", "expectedRevision":"0",
            "references":[{"name":"guide.txt","content":"REFERENCE_ONE"}]
        }),
    )
    .await;
    assert_eq!(status, 200, "{skill}");
    let pin = json!({"id":skill["id"],"revision":"1"});
    let (status, first) = rpc(
        &app,
        "SendMessage",
        "alice",
        "editor",
        json!({
            "notebook":"sales","helper":"go","prompt":"review","expectedRevision":"0","skill":pin
        }),
    )
    .await;
    assert_eq!(status, 200, "{first}");
    assert_eq!(first["messages"][0]["skills"][0]["revision"], "1");
    assert!(seen.lock().unwrap()[0]["messages"][0]["content"]
        .as_str()
        .unwrap()
        .contains("SKILL_VERSION_ONE"));
    let (status, updated) = rpc(&app, "PutSkill", "alice", "editor", json!({
        "id":skill["id"],"title":"sql-review","instructions":"SKILL_VERSION_TWO","expectedRevision":"1"
    })).await;
    assert_eq!(status, 200, "{updated}");
    let (status, inherited) = rpc(
        &app,
        "SendMessage",
        "alice",
        "editor",
        json!({
            "notebook":"sales","helper":"go","prompt":"again","expectedRevision":"1"
        }),
    )
    .await;
    assert_eq!(status, 200, "{inherited}");
    let system = seen.lock().unwrap()[1]["messages"][0]["content"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(system.contains("SKILL_VERSION_ONE"));
    assert!(system.contains("REFERENCE_ONE"));
    assert!(!system.contains("SKILL_VERSION_TWO"));
    let (status, upgraded) = rpc(
        &app,
        "SendMessage",
        "alice",
        "editor",
        json!({
            "notebook":"sales","helper":"go","prompt":"upgrade","expectedRevision":"2",
            "skill":{"id":skill["id"],"revision":"2"}
        }),
    )
    .await;
    assert_eq!(status, 200, "{upgraded}");
    assert!(seen.lock().unwrap()[2]["messages"][0]["content"]
        .as_str()
        .unwrap()
        .contains("SKILL_VERSION_TWO"));
    let (status, cleared) = rpc(
        &app,
        "SendMessage",
        "alice",
        "editor",
        json!({
            "notebook":"sales","helper":"go","prompt":"clear","expectedRevision":"3",
            "skill":{"id":"","revision":"0"}
        }),
    )
    .await;
    assert_eq!(status, 200, "{cleared}");
    let system = seen.lock().unwrap()[3]["messages"][0]["content"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(!system.contains("SKILL_VERSION_"));
    let (status, unpinned) = rpc(
        &app,
        "SendMessage",
        "alice",
        "editor",
        json!({
            "notebook":"sales","helper":"go","prompt":"still clear","expectedRevision":"4"
        }),
    )
    .await;
    assert_eq!(status, 200, "{unpinned}");
    assert!(!seen.lock().unwrap()[4]["messages"][0]["content"]
        .as_str()
        .unwrap()
        .contains("SKILL_VERSION_"));
    task.abort();
}

#[tokio::test]
async fn revoked_skill_history_blocks_next_upstream_request() {
    let (app, seen, task) = setup().await;
    let (status, skill) = rpc(
        &app,
        "PutSkill",
        "admin",
        "admin",
        json!({
            "title":"Shared guidance","instructions":"ORG_SKILL","expectedRevision":"0"
        }),
    )
    .await;
    assert_eq!(status, 200, "{skill}");
    let (status, shared) = rpc(&app, "ShareSkill", "admin", "admin", json!({
        "id":skill["id"],"expectedSharingRevision":skill["sharingRevision"],"audience":"organization"
    })).await;
    assert_eq!(status, 200, "{shared}");
    let (status, first) = rpc(
        &app,
        "SendMessage",
        "alice",
        "editor",
        json!({
            "notebook":"sales","helper":"go","prompt":"review","expectedRevision":"0",
            "skill":{"id":skill["id"],"revision":"1"}
        }),
    )
    .await;
    assert_eq!(status, 200, "{first}");
    assert_eq!(seen.lock().unwrap().len(), 1);
    let (status, revoked) = rpc(&app, "ShareSkill", "admin", "admin", json!({
        "id":skill["id"],"expectedSharingRevision":shared["sharingRevision"],"audience":"private"
    })).await;
    assert_eq!(status, 200, "{revoked}");
    let (status, refused) = rpc(
        &app,
        "SendMessage",
        "alice",
        "editor",
        json!({
            "notebook":"sales","helper":"go","prompt":"again","expectedRevision":"1",
            "skill":{"id":"","revision":"0"}
        }),
    )
    .await;
    assert_eq!(status, 403, "{refused}");
    assert_eq!(seen.lock().unwrap().len(), 1);
    assert!(refused.to_string().contains("new session"));
    task.abort();
}

#[tokio::test]
async fn deleted_skill_history_blocks_replay_but_preserves_messages() {
    let (app, seen, task) = setup().await;
    let (status, skill) = rpc(
        &app,
        "PutSkill",
        "admin",
        "admin",
        json!({
            "title":"Shared guidance","instructions":"ORG_SKILL","expectedRevision":"0"
        }),
    )
    .await;
    assert_eq!(status, 200, "{skill}");
    let (status, shared) = rpc(&app, "ShareSkill", "admin", "admin", json!({
        "id":skill["id"],"expectedSharingRevision":skill["sharingRevision"],"audience":"organization"
    })).await;
    assert_eq!(status, 200, "{shared}");
    let (status, first) = rpc(
        &app,
        "SendMessage",
        "alice",
        "editor",
        json!({
            "notebook":"sales","helper":"go","prompt":"review","expectedRevision":"0",
            "skill":{"id":skill["id"],"revision":"1"}
        }),
    )
    .await;
    assert_eq!(status, 200, "{first}");
    assert_eq!(seen.lock().unwrap().len(), 1);
    let (status, revoked) = rpc(&app, "DeleteSkill", "admin", "admin", json!({
        "id":skill["id"],"expectedRevision":"1","expectedSharingRevision":shared["sharingRevision"]
    })).await;
    assert_eq!(status, 200, "{revoked}");
    let (status, refused) = rpc(
        &app,
        "SendMessage",
        "alice",
        "editor",
        json!({
            "notebook":"sales","helper":"go","prompt":"again","expectedRevision":"1",
            "skill":{"id":"","revision":"0"}
        }),
    )
    .await;
    assert_eq!(status, 403, "{refused}");
    assert_eq!(seen.lock().unwrap().len(), 1);
    assert!(refused.to_string().contains("new session"));
    let (status, retained) = rpc(
        &app,
        "GetConversation",
        "alice",
        "editor",
        json!({"notebook":"sales"}),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(retained["messages"], first["messages"]);
    task.abort();
}

#[tokio::test]
async fn personal_defaults_and_multiple_skills_are_explicit_and_isolated() {
    let (app, seen, task) = setup().await;
    let mut pins = Vec::new();
    for text in ["DEFAULT_ALPHA", "DEFAULT_BETA"] {
        let (status, skill) = rpc(
            &app,
            "PutSkill",
            "alice",
            "editor",
            json!({"title":text,"instructions":text,"expectedRevision":"0"}),
        )
        .await;
        assert_eq!(status, 200);
        pins.push(json!({"id":skill["id"],"revision":"1"}));
    }
    let (status, defaults) = rpc(
        &app,
        "PutSkillDefaults",
        "alice",
        "editor",
        json!({"expectedRevision":"0","skills":pins}),
    )
    .await;
    assert_eq!(status, 200, "{defaults}");
    let (_, bob) = rpc(&app, "GetSkillDefaults", "bob", "editor", json!({})).await;
    assert!(bob["skills"].as_array().is_none_or(Vec::is_empty));
    let (status, _) = rpc(
        &app,
        "PutSkillDefaults",
        "alice",
        "editor",
        json!({"expectedRevision":"0","skills":[]}),
    )
    .await;
    assert_ne!(status, 200, "stale preferences must conflict");
    let (status, first) = rpc(
        &app,
        "SendMessage",
        "alice",
        "editor",
        json!({"notebook":"sales","helper":"go","prompt":"review","expectedRevision":"0"}),
    )
    .await;
    assert_eq!(status, 200, "{first}");
    assert_eq!(first["messages"][0]["skills"].as_array().unwrap().len(), 2);
    let system = seen.lock().unwrap()[0]["messages"][0]["content"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(system.contains("DEFAULT_ALPHA") && system.contains("DEFAULT_BETA"));
    let (status, _) = rpc(
        &app,
        "PutSkillDefaults",
        "alice",
        "editor",
        json!({"expectedRevision":defaults["revision"],"skills":[]}),
    )
    .await;
    assert_eq!(status, 200);
    let (status, inherited) = rpc(
        &app,
        "SendMessage",
        "alice",
        "editor",
        json!({"notebook":"sales","helper":"go","prompt":"keep pins","expectedRevision":"1"}),
    )
    .await;
    assert_eq!(status, 200, "{inherited}");
    assert_eq!(
        inherited["messages"][2]["skills"].as_array().unwrap().len(),
        2
    );
    let (status, cleared) = rpc(&app,"SendMessage","alice","editor",json!({"notebook":"sales","helper":"go","prompt":"off","expectedRevision":"2","selectedSkills":{"skills":[]}})).await;
    assert_eq!(status, 200, "{cleared}");
    assert!(!seen.lock().unwrap()[2]["messages"][0]["content"]
        .as_str()
        .unwrap()
        .contains("DEFAULT_"));
    let calls = seen.lock().unwrap().len();
    let (status, _) = rpc(&app,"SendMessage","alice","editor",json!({"notebook":"sales","helper":"go","prompt":"duplicate","expectedRevision":"3","selectedSkills":{"skills":[pins[0],pins[0]]}})).await;
    assert_eq!(status, 400);
    assert_eq!(seen.lock().unwrap().len(), calls);
    task.abort();
}

#[tokio::test]
async fn session_deletion_is_owned_revision_checked_and_does_not_resurrect() {
    let store = Arc::new(InMemoryConversations::default());
    let (app, seen, task) = setup_store(store.clone()).await;
    let (status, first) = rpc(
        &app,
        "NewConversation",
        "alice",
        "editor",
        json!({"notebook":"sales"}),
    )
    .await;
    assert_eq!(status, 200);
    let (_, kept) = rpc(
        &app,
        "NewConversation",
        "alice",
        "editor",
        json!({"notebook":"sales"}),
    )
    .await;
    let id = first["id"].as_str().unwrap();
    let (status, _) = rpc(&app, "SendMessage", "alice", "editor", json!({"notebook":"sales","session":id,"helper":"go","prompt":"private question","expectedRevision":"0"})).await;
    assert_eq!(status, 200);
    let deletion = json!({"notebook":"sales","session":id,"expectedRevision":"1"});
    assert_eq!(
        rpc(&app, "DeleteConversation", "", "", deletion.clone())
            .await
            .0,
        401
    );
    assert_eq!(
        rpc(&app, "DeleteConversation", "bob", "admin", deletion.clone())
            .await
            .0,
        403
    );
    for override_fields in [json!({"notebook":"other"}), json!({"cell":"c1"})] {
        let mut request = deletion.clone();
        request
            .as_object_mut()
            .unwrap()
            .extend(override_fields.as_object().unwrap().clone());
        assert_eq!(
            rpc(&app, "DeleteConversation", "alice", "editor", request)
                .await
                .0,
            404
        );
    }
    assert_eq!(
        rpc(
            &app,
            "DeleteConversation",
            "alice",
            "editor",
            json!({"notebook":"sales","session":id})
        )
        .await
        .0,
        400
    );
    assert_eq!(
        rpc(
            &app,
            "DeleteConversation",
            "alice",
            "editor",
            json!({"notebook":"sales","session":id,"expectedRevision":"0"})
        )
        .await
        .0,
        409
    );
    let mut current = store.get_session("alice", "sales", id).await.unwrap();
    current.pending=Some(serde_json::from_value(json!({"id":"turn","user":current.messages[0],"messages":[],"tools":[],"call":null,"phase":"executing","calls":0,"expires_at":0})).unwrap());
    let pending = store.save_turn("alice", "sales", 1, current).await.unwrap();
    assert_eq!(
        rpc(
            &app,
            "DeleteConversation",
            "alice",
            "editor",
            json!({"notebook":"sales","session":id,"expectedRevision":pending.revision.to_string()})
        )
        .await
        .0,
        409
    );
    let mut cleared = pending.clone();
    cleared.pending = None;
    let cleared = store
        .save_turn("alice", "sales", pending.revision, cleared)
        .await
        .unwrap();
    let request =
        json!({"notebook":"sales","session":id,"expectedRevision":cleared.revision.to_string()});
    let (a, b) = tokio::join!(
        rpc(
            &app,
            "DeleteConversation",
            "alice",
            "editor",
            request.clone()
        ),
        rpc(&app, "DeleteConversation", "alice", "editor", request)
    );
    assert_eq!(
        [a.0, b.0]
            .into_iter()
            .filter(|status| *status == 200)
            .count(),
        1
    );
    assert!([a.0, b.0].contains(&404));
    let (_, listed) = rpc(
        &app,
        "ListConversations",
        "alice",
        "editor",
        json!({"notebook":"sales"}),
    )
    .await;
    assert_eq!(listed["sessions"].as_array().unwrap().len(), 1);
    assert_eq!(listed["sessions"][0]["id"], kept["id"]);
    assert_eq!(
        rpc(
            &app,
            "GetConversation",
            "alice",
            "editor",
            json!({"notebook":"sales","session":id})
        )
        .await
        .0,
        404
    );
    assert_eq!(rpc(&app,"SendMessage","alice","editor",json!({"notebook":"sales","session":id,"helper":"go","prompt":"stale tab","expectedRevision":cleared.revision.to_string()})).await.0,404);
    assert_eq!(seen.lock().unwrap().len(), 1);
    assert_eq!(
        rpc(
            &app,
            "DeleteConversation",
            "alice",
            "editor",
            json!({"notebook":"sales","session":kept["id"],"expectedRevision":"0"})
        )
        .await
        .0,
        200
    );
    assert!(store.list("alice", "sales").await.unwrap().is_empty());
    let (_, cell) = rpc(
        &app,
        "NewConversation",
        "alice",
        "editor",
        json!({"notebook":"sales","cell":"c1"}),
    )
    .await;
    assert_eq!(
        rpc(
            &app,
            "DeleteConversation",
            "alice",
            "editor",
            json!({"notebook":"sales","cell":"c1","session":cell["id"],"expectedRevision":"0"})
        )
        .await
        .0,
        200
    );
    task.abort();
}

struct ChatAuthority(Mutex<CurrentIdentity>);

#[async_trait::async_trait]
impl CurrentIdentityProvider for ChatAuthority {
    async fn current(&self, _: &str) -> Result<CurrentIdentity> {
        Ok(self.0.lock().unwrap().clone())
    }
    async fn group_exists(&self, _: &str) -> Result<bool> {
        Ok(true)
    }
}

#[tokio::test]
async fn managed_ai_viewer_with_chat_grant() {
    let (mut state, seen, task) = fixture(
        Arc::new(InMemoryConversations::default()),
        CatalogRegistry::new(),
        vec![],
    )
    .await;
    let group = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    let uuid = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
    let authority = Arc::new(ChatAuthority(Mutex::new(CurrentIdentity {
        active: true,
        user_uuid: uuid.into(),
        roles: vec![Role::Viewer],
        groups: vec![group.into()],
    })));
    state.current_identity = Some(authority.clone());
    state.dev_login = false;
    let mut config = state.llm.get("alice", "go").await.unwrap().unwrap();
    state.access=Some(Arc::new(serde_json::from_value(json!({
        "version":1,"revision":"r7",
        "groups":{(group):{"profile":"user","catalogs":[],"compute":[],"ai":[{"model":"summary","action":"chat"}]}},
        "models":{"summary":{"model":"test","base_url":config.base_url,"token_env":"ASTER_AI_TOKEN_SUMMARY"}}
    })).unwrap()));
    let secrets = InMemorySecrets::new();
    secrets.set("ASTER_AI_TOKEN_SUMMARY", "fixture");
    state.secrets = Arc::new(secrets);
    config.id = "wrong".into();
    config.base_url.push_str("/other");
    state.llm.put(config).await.unwrap();
    let session = state
        .sessions
        .create_verified(
            &Identity {
                subject: "alice".into(),
                roles: vec![Role::Viewer],
                groups: vec![],
                user_uuid: Some(uuid.into()),
                display_name: None,
            },
            None,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs() as i64,
        )
        .await
        .unwrap();
    let history = state.conversations.clone();
    let preferences = state.user_state.clone();
    let router = app(Arc::new(state));
    for (action, expected) in [("chat", 2), ("generate_sql", 0)] {
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/llm?action={action}"))
                    .header("cookie", format!("aster_session={}", session.sid))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        let payload = to_bytes(response.into_body(), 4096).await.unwrap();
        let models = serde_json::from_slice::<Value>(&payload).unwrap();
        assert_eq!(models.as_array().unwrap().len(), expected);
        assert!(!models.to_string().contains("wrong"));
    }
    let call = |uri: &str, body: Value| {
        router.clone().oneshot(
            Request::builder()
                .method("POST")
                .uri(uri)
                .header("cookie", format!("aster_session={}", session.sid))
                .header("content-type", "application/json")
                .header("connect-protocol-version", "1")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
    };
    let send = |helper: &str, revision: &str| {
        call(
            "/aster.v1.Aster/SendMessage",
            json!({"notebook":"sales","helper":helper,"prompt":"hello","expectedRevision":revision}),
        )
    };
    let select = |helper: &str| {
        call(
            "/aster.v1.Aster/PutNotebookHelper",
            json!({"notebook":"sales","helper":helper}),
        )
    };
    assert_eq!(select("shared/summary").await.unwrap().status(), 200);
    assert_eq!(select("personal/wrong").await.unwrap().status(), 403);
    assert_eq!(send("personal/go", "0").await.unwrap().status(), 200);
    assert_eq!(send("shared/summary", "1").await.unwrap().status(), 200);
    assert_eq!(send("personal/wrong", "2").await.unwrap().status(), 403);
    for helper in ["personal/go", "shared/summary"] {
        assert_eq!(
            call("/api/ai", json!({"helper":helper,"prompt":"hello"}))
                .await
                .unwrap()
                .status(),
            403
        );
    }
    // A persisted confirmation must be checked against the stored action, even
    // if the client names a different helper when resuming the turn.
    let mut conversation = history.get("alice", "sales").await.unwrap();
    conversation.pending = Some(aster_core::conversation::ToolTurn {
        id: "pending".into(),
        user: conversation.messages[2].clone(),
        messages: vec![],
        tools: vec![],
        call: Some(aster_core::conversation::NotebookToolCall {
            connection: "fixture".into(),
            tool: "write".into(),
            arguments: "{}".into(),
            call_id: "call".into(),
            confirmation: "nonce".into(),
        }),
        phase: "confirmation".into(),
        calls: 0,
        expires_at: i64::MAX,
    });
    let pending = history
        .save_turn("alice", "sales", 2, conversation)
        .await
        .unwrap();
    authority.0.lock().unwrap().groups.clear();
    let response=call("/aster.v1.Aster/SendMessage",json!({
        "notebook":"sales","session":pending.id,"helper":"personal/go","toolConfirmation":"nonce","expectedRevision":"3"
    })).await.unwrap();
    assert_eq!(response.status(), 403);
    assert_eq!(history.get("alice", "sales").await.unwrap().revision, 3);
    assert_eq!(send("personal/go", "3").await.unwrap().status(), 403);
    assert_eq!(send("shared/summary", "3").await.unwrap().status(), 403);
    let choice = call(
        "/aster.v1.Aster/GetNotebookHelper",
        json!({"notebook":"sales"}),
    )
    .await
    .unwrap();
    assert_eq!(choice.status(), 200);
    let payload = to_bytes(choice.into_body(), 1024).await.unwrap();
    assert!(serde_json::from_slice::<Value>(&payload).unwrap()["helper"].is_null());
    assert_eq!(
        preferences
            .get_helper("alice", "sales")
            .await
            .unwrap()
            .as_deref(),
        Some("shared/summary")
    );
    authority.0.lock().unwrap().roles = vec![Role::Admin];
    assert_eq!(
        call(
            "/aster.v1.Aster/PutPersonalModelPolicy",
            json!({"subjects":["alice"],"expectedRevision":"0"})
        )
        .await
        .unwrap()
        .status(),
        403
    );
    assert_eq!(seen.lock().unwrap().len(), 2);
    task.abort();
}

#[tokio::test]
async fn sql_assistance_uses_authorized_dialect_and_catalog() {
    let mut catalogs = CatalogRegistry::new();
    catalogs.register(Arc::new(OrdersCatalog {
        id: CatalogId::new("polaris"),
    }));
    let (mut state, seen, task) =
        fixture(Arc::new(InMemoryConversations::default()), catalogs, vec![]).await;
    state
        .engines
        .register(Arc::new(aster_engines::TrinoEngine::new(
            "warehouse",
            "http://unused",
            None,
        )));
    state
        .engines
        .register(Arc::new(aster_engines::SparkEngine::new(
            "batch",
            "http://unused",
            None,
        )));
    state.engines.register(Arc::new(
        aster_engines::StarRocksEngine::new("realtime", "http://unused", None, None).unwrap(),
    ));
    state
        .engines
        .register(Arc::new(aster_engines::TrinoEngine::new(
            "revoked",
            "http://unused",
            None,
        )));
    let grants = InMemoryGrants::new();
    grants.grant("alice", "realtime");
    grants.grant("alice", "warehouse");
    grants.grant("alice", "batch");
    state.grants = Arc::new(grants);
    state.config.catalog_bindings = ["warehouse", "batch", "realtime", "revoked"]
        .into_iter()
        .map(|engine| CatalogBindingConfig {
            engine: engine.into(),
            catalog: "polaris".into(),
            native_catalog: "iceberg".into(),
            policy: BindingPolicy::Unprotected,
        })
        .collect();
    let app = app(Arc::new(state));
    let body = |engine: &str| json!({"notebook":"sales","helper":"go","prompt":"show orders","expectedRevision":"0","target":{"engine":engine,"catalogContext":"polaris","schema":"sales"}});
    let (status, response) = rpc(&app, "SendMessage", "alice", "editor", body("warehouse")).await;
    assert_eq!(status, 200, "{response}");
    let complete = |engine: &str| {
        Request::builder()
            .method("POST")
            .uri("/api/ai")
            .header("content-type", "application/json")
            .header("cookie", "aster_subject=alice; aster_roles=editor")
            .body(Body::from(body(engine).to_string()))
            .unwrap()
    };
    for (engine, status) in [
        ("batch", 200),
        ("realtime", 200),
        ("missing", 403),
        ("revoked", 403),
    ] {
        assert_eq!(
            app.clone()
                .oneshot(complete(engine))
                .await
                .unwrap()
                .status(),
            status
        );
    }
    let calls = seen.lock().unwrap();
    assert_eq!(calls.len(), 3);
    for (call, dialect) in calls.iter().zip(["Trino", "Spark SQL", "StarRocks SQL"]) {
        let system = call["messages"][0]["content"].as_str().unwrap();
        for fragment in [dialect, "iceberg", "sales", "order_id"] {
            assert!(
                system.contains(fragment),
                "{fragment} missing from {system}"
            );
        }
        assert!(!system.contains("http://unused"));
    }
    task.abort();
}

#[tokio::test]
async fn identifier_suggestions_use_selected_schema_without_model_calls() {
    let mut catalogs = CatalogRegistry::new();
    catalogs.register(Arc::new(OrdersCatalog {
        id: CatalogId::new("polaris"),
    }));
    let (mut state, seen, task) =
        fixture(Arc::new(InMemoryConversations::default()), catalogs, vec![]).await;
    state
        .engines
        .register(Arc::new(aster_engines::TrinoEngine::new(
            "fixture",
            "http://unused",
            None,
        )));
    let grants = InMemoryGrants::new();
    grants.grant("alice", "fixture");
    state.grants = Arc::new(grants);
    let app = app(Arc::new(state));
    for (sql, schema, expected) in [
        ("orders.or", "sales", "order_id"),
        ("SELECT\u{a0}orders.or", "sales", "order_id"),
        ("\"orders\".or", "sales", "order_id"),
        ("`orders`.or", "sales", "order_id"),
        ("polaris.sa", "", "sales"),
        ("polaris.sales.ord", "", "orders"),
        ("polaris.sales.orders.or", "", "order_id"),
        ("other.sales.ord", "", ""),
    ] {
        let request = Request::builder().method("POST").uri("/api/sql/complete")
            .header("content-type","application/json").header("cookie","aster_subject=alice; aster_roles=editor")
            .body(Body::from(json!({"sql":sql,"target":{"engine":"fixture","catalogContext":"polaris","schema":schema}}).to_string())).unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), 200);
        let choices: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 65536).await.unwrap()).unwrap();
        if expected.is_empty() {
            assert_eq!(choices, json!([]), "{sql}");
        } else {
            assert_eq!(choices[0]["label"], expected, "{sql}");
        }
    }
    assert!(seen.lock().unwrap().is_empty());
    task.abort();
}

#[tokio::test]
async fn protected_simulation_supplies_only_the_authorized_dialect() {
    // Run the simulation flag in a separate process so other policy tests stay isolated.
    if std::env::var("ASTER_ALLOW_PROTECTED_METADATA").as_deref() != Ok("1") {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .env("ASTER_ALLOW_PROTECTED_METADATA", "1")
            .args([
                "--exact",
                "protected_simulation_supplies_only_the_authorized_dialect",
            ])
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let mut catalogs = CatalogRegistry::new();
    catalogs.register(Arc::new(OrdersCatalog {
        id: CatalogId::new("polaris"),
    }));
    let (mut state, seen, task) =
        fixture(Arc::new(InMemoryConversations::default()), catalogs, vec![]).await;
    state.config.catalog_bindings[0].policy = BindingPolicy::Protected;
    state.engines.register(Arc::new(
        aster_engines::StarRocksEngine::new("fixture", "http://unused", None, None).unwrap(),
    ));
    let grants = InMemoryGrants::new();
    grants.grant("alice", "fixture");
    state.grants = Arc::new(grants);
    let app = app(Arc::new(state));
    let mut body =
        json!({"notebook":"sales","helper":"go","prompt":"show orders","expectedRevision":"0"});
    assert_eq!(
        rpc(&app, "SendMessage", "alice", "editor", body.clone())
            .await
            .0,
        403
    );
    body["target"] = json!({"engine":"fixture","catalogContext":"polaris","schema":"sales"});
    let (status, response) = rpc(&app, "SendMessage", "alice", "editor", body.clone()).await;
    assert_eq!(status, 200, "{response}");
    let request = Request::builder()
        .method("POST")
        .uri("/api/ai")
        .header("content-type", "application/json")
        .header("cookie", "aster_subject=alice; aster_roles=editor")
        .body(Body::from(body.to_string()))
        .unwrap();
    assert_eq!(app.oneshot(request).await.unwrap().status(), 200);
    let calls = seen.lock().unwrap();
    assert_eq!(calls.len(), 2);
    for call in calls.iter() {
        let system = call["messages"][0]["content"].as_str().unwrap();
        assert!(system.contains("StarRocks SQL"));
        assert!(!system.contains("polaris") && !system.contains("order_id"));
    }
    task.abort();
}
