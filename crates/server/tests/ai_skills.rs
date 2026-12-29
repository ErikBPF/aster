use std::sync::atomic::Ordering;
use std::sync::Arc;

use aster_core::*;
use aster_server::{app, AppState, DestinationPolicy, Keyring, Metrics, SharedModels};
use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use axum::Router;
use base64::Engine;
use serde_json::{json, Value};
use tower::ServiceExt;

#[path = "support/browser_report.rs"]
mod browser_report;
const BROWSER_SCRIPT: &str = "tests/ai-registry-browser.py";

fn registry_flows(names: &[&str]) {
    browser_report::check(names);
}

#[test]
fn browser_registers_inert_skill() {
    registry_flows(&["skills_versioning"]);
}

#[tokio::test]
async fn admin_publishes_skill_with_visible_organization_scope() {
    registry_flows(&["admin_controls"]);
    let app = skill_app().await;
    let (status, skill) = rpc(
        &app,
        "PutSkill",
        "alice",
        "admin",
        json!({"title":"SQL review","instructions":"Check joins"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = rpc(&app,"ShareSkill","alice","admin",
        json!({"id":skill["id"],"expectedSharingRevision":skill["sharingRevision"],"audience":"organization"})).await;
    assert_eq!(status, StatusCode::OK);
    let (status, list) = rpc(&app, "ListSkills", "bob", "editor", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list["skills"][0]["id"], skill["id"]);
    assert_eq!(list["skills"][0]["audience"], "organization");
}

#[tokio::test]
async fn admin_grant_unlocks_private_registration() {
    registry_flows(&["personal_permission", "admin_controls", "personal_token"]);
    let mut state = skill_state().await;
    state.personal_model_policy = Arc::new(InMemoryPersonalModelPolicy::default());
    let app = app(Arc::new(state));
    let registration = json!({"id":"mine","baseUrl":"https://models.example/v1","model":"sql","token":"fixture-only-token"});
    assert_eq!(
        rpc(
            &app,
            "PutPersonalModel",
            "alice",
            "editor",
            registration.clone()
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        rpc(
            &app,
            "PutPersonalModelPolicy",
            "admin",
            "admin",
            json!({"expectedRevision":"0","subjects":["alice"]})
        )
        .await
        .0,
        StatusCode::OK
    );
    let (status, saved) = rpc(&app, "PutPersonalModel", "alice", "editor", registration).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(saved["ref"], "personal/mine");
    assert!(!saved.to_string().contains("fixture-only-token"));
    let (status, list) = request(&app, "GET", "/api/llm", "alice", "editor", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list[0]["ref"], "personal/mine");
    assert!(!list.to_string().contains("fixture-only-token"));
}

#[test]
fn browser_skill_import_preserves_private_draft() {
    registry_flows(&[
        "skill_import_is_private_unsaved_draft",
        "skill_import_rejects_paths_without_losing_draft",
        "malformed_import_matrix_preserves_draft",
    ]);
}

#[test]
fn browser_skill_load_preserves_new_edits() {
    registry_flows(&["pending_read_keeps_newer_edits"]);
}

#[test]
fn browser_export_uses_saved_skill() {
    registry_flows(&["historical_export_uses_saved_content"]);
}

#[test]
fn browser_skill_library_actions() {
    registry_flows(&["explicit_skill_actions", "shared_skill_read_only"]);
}

#[test]
fn browser_skill_asset_editor() {
    registry_flows(&[
        "skill_assets_and_confirmed_delete",
        "asset_paths_preserve_existing_packages",
    ]);
}

#[test]
fn browser_skill_file_navigation() {
    registry_flows(&["file_navigator_groups_paths_and_keeps_selection"]);
}

#[test]
fn browser_skill_package_validation() {
    registry_flows(&[
        "malformed_import_matrix_preserves_draft",
        "invalid_utf8_and_surrogates_are_rejected",
        "markdown_and_unicode_byte_boundaries",
    ]);
}

#[test]
fn browser_skill_export_waits_for_read() {
    registry_flows(&["export_waits_for_selected_version"]);
}

#[test]
fn browser_compact_assistant_controls() {
    registry_flows(&[
        "compact_composer_controls",
        "conversation_pins",
        "notebook_mcp_controls_and_confirmation",
    ]);
}

async fn skill_state() -> AppState {
    let keyset = json!({"v1": base64::engine::general_purpose::STANDARD.encode([7u8; 32])});
    let shared_models = SharedModels::new(
        Arc::new(InMemorySharedModels::default()),
        DestinationPolicy::parse("https://approved.example.invalid").unwrap(),
        Keyring::parse("v1", &keyset.to_string()).unwrap(),
    );
    let notebooks = Arc::new(SalesNotebook);
    let notebook_owners = Arc::new(InMemoryNotebookOwners::default());
    notebook_owners
        .change(NotebookOwnerChange {
            source: notebooks.source_key(),
            id: "sales".into(),
            expected_owner: None,
            owner: "alice".into(),
            source_blob: notebooks.snapshot("sales").await.unwrap().content_revision,
            actor: "alice".into(),
            reason: Some("shared-model fixture notebook".into()),
        })
        .await
        .unwrap();
    AppState {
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
            engines: vec![],
            catalogs: vec![],
            catalog_bindings: vec![],
            default_engine: None,
            default_catalog: None,
        },
        engines: EngineRegistry::new(),
        catalogs: CatalogRegistry::new(),
        grants: Arc::new(InMemoryGrants::new()),
        audit: Arc::new(InMemoryAudit::new()),
        notebooks,
        notebook_owners,
        notebook_write: Arc::new(tokio::sync::Mutex::new(())),
        team_workspaces: None,
        durable_workspaces: None,
        team_git_targets: None,
        llm: Arc::new(InMemoryLlm::new()),
        shared_models: Some(Arc::new(shared_models)),
        current_identity: None,
        access: None,
        shared_model_use_enabled: false,
        conversations: Arc::new(InMemoryConversations::default()),
        exchanges: Arc::new(InMemoryExchanges::default()),
        compiled_contracts: None,
        contracts: Arc::new(vec![]),
        http: reqwest::Client::new(),
        sessions: Arc::new(InMemorySessions::new(3600)),
        handshakes: Arc::new(InMemoryHandshakes::new(300)),
        session_ttl_seconds: 3600,
        user_state: Arc::new(InMemoryUserState::new()),
        secrets: Arc::new(InMemorySecrets::new()),
        identity: None,
        dev_login: true,
        metrics: Arc::new(Metrics::new()),
    }
}
async fn skill_app() -> Router {
    app(Arc::new(skill_state().await))
}

struct SalesNotebook;

#[async_trait::async_trait]
impl NotebookStore for SalesNotebook {
    async fn get(&self, id: &str) -> Result<Notebook> {
        if id != "sales" {
            return Err(CoreError::NotFound("notebook".into()));
        }
        Ok(Notebook {
            context: None,
            id: id.into(),
            title: "Sales".into(),
            engine: None,
            cells: vec![],
        })
    }
    async fn snapshot(&self, id: &str) -> Result<NotebookSnapshot> {
        Ok(NotebookSnapshot {
            notebook: self.get(id).await?,
            content_revision: "1".repeat(40),
        })
    }
    async fn save(&self, _: &Notebook, _: &str) -> Result<String> {
        Err(CoreError::NotFound("no notebooks".into()))
    }
    async fn list(&self, _: &str) -> Result<Vec<String>> {
        Ok(vec!["sales".into()])
    }
}

async fn request(
    app: &Router,
    method: &str,
    path: &str,
    subject: &str,
    role: &str,
    body: Value,
) -> (StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header("x-aster-subject", subject)
                .header("x-aster-roles", role)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, body)
}

async fn rpc(
    app: &Router,
    method: &str,
    subject: &str,
    role: &str,
    body: Value,
) -> (StatusCode, Value) {
    request(
        app,
        "POST",
        &format!("/aster.v1.Aster/{method}"),
        subject,
        role,
        body,
    )
    .await
}
#[tokio::test]
async fn private_skills_are_versioned_and_owner_only() {
    let app = skill_app().await;
    let (status, first)=rpc(&app,"PutSkill","alice","editor",json!({"title":"SQL review","instructions":"Review joins","references":[{"name":"rules.md","content":"Check nulls"}]})).await;
    assert_eq!(status, StatusCode::OK, "registration: {first}");
    let created_at_ms = first["createdAtMs"]
        .as_str()
        .unwrap()
        .parse::<i64>()
        .unwrap();
    assert!(
        created_at_ms > 1_000_000_000_000,
        "createdAtMs must use epoch milliseconds: {created_at_ms}"
    );
    let id = first["id"].as_str().unwrap();
    let (_, hidden) = rpc(&app, "ListSkills", "bob", "editor", json!({})).await;
    assert!(hidden["skills"]
        .as_array()
        .is_none_or(|rows| rows.is_empty()));
    assert_eq!(
        rpc(&app, "GetSkill", "bob", "editor", json!({"id":id}))
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        rpc(
            &app,
            "PutSkill",
            "bob",
            "editor",
            json!({"id":id,"expectedRevision":"1","title":"stolen","instructions":"evil"})
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    let (status,second)=rpc(&app,"PutSkill","alice","editor",json!({"id":id,"expectedRevision":"1","title":"SQL review","instructions":"Review joins and filters"})).await;
    assert_eq!(status, StatusCode::OK, "update {second}");
    let (status, old) = rpc(
        &app,
        "GetSkill",
        "alice",
        "editor",
        json!({"id":id,"revision":"1"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(old["instructions"], "Review joins");
    assert_eq!(
        rpc(
            &app,
            "PutSkill",
            "alice",
            "editor",
            json!({"id":id,"expectedRevision":"1","title":"stale","instructions":"stale"})
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    let (_, versions) = rpc(
        &app,
        "ListSkillVersions",
        "alice",
        "editor",
        json!({"id":id}),
    )
    .await;
    assert_eq!(versions["skills"].as_array().unwrap().len(), 2);
}
#[tokio::test]
async fn organization_sharing_requires_admin_and_revocation_hides_old_versions() {
    let app = skill_app().await;
    let (status, skill) = rpc(
        &app,
        "PutSkill",
        "alice",
        "editor",
        json!({"title":"Rules","instructions":"Rules"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{skill}");
    let id = skill["id"].as_str().unwrap();
    assert_eq!(
        rpc(
            &app,
            "ShareSkill",
            "alice",
            "editor",
            json!({"id":id,"expectedSharingRevision":"1","audience":"organization"})
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    let (status, shared) = rpc(
        &app,
        "ShareSkill",
        "alice",
        "admin",
        json!({"id":id,"expectedSharingRevision":"1","audience":"organization"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{shared}");
    assert_eq!(
        rpc(
            &app,
            "GetSkill",
            "bob",
            "editor",
            json!({"id":id,"revision":"1"})
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        rpc(
            &app,
            "ShareSkill",
            "alice",
            "admin",
            json!({"id":id,"expectedSharingRevision":"2","audience":"private"})
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        rpc(
            &app,
            "GetSkill",
            "bob",
            "editor",
            json!({"id":id,"revision":"1"})
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        rpc(&app, "ListSkillVersions", "bob", "editor", json!({"id":id}))
            .await
            .0,
        StatusCode::FORBIDDEN
    );
}

struct Current(
    std::sync::Mutex<Option<CurrentIdentity>>,
    std::sync::atomic::AtomicUsize,
);
#[async_trait::async_trait]
impl CurrentIdentityProvider for Current {
    async fn current(&self, _: &str) -> Result<CurrentIdentity> {
        self.1.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.0
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| CoreError::Storage("authority unavailable".into()))
    }
    async fn group_exists(&self, _: &str) -> Result<bool> {
        Ok(true)
    }
}
fn install_analytics_team(state: &mut AppState, group: &str) -> tempfile::TempDir {
    let temporary = tempfile::tempdir().unwrap();
    state.team_workspaces = Some(Arc::new(
        aster_server::TeamWorkspaces::new(
            temporary.path(),
            std::collections::HashMap::from([(
                "analytics".into(),
                aster_server::TeamPolicy {
                    member_claim: group.into(),
                    maintainer_claim: group.into(),
                    allowed_repositories: std::collections::HashSet::from(["acme/data".into()]),
                    local_repositories: Default::default(),
                },
            )]),
        )
        .unwrap(),
    ));
    temporary
}

#[tokio::test]
async fn team_skill_rechecks_membership_and_fails_closed_on_authority_failure() {
    let mut state = skill_state().await;
    let group = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    let user = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
    let current = CurrentIdentity {
        user_uuid: user.into(),
        active: true,
        roles: vec![Role::Editor],
        groups: vec![group.into()],
    };
    let authority = Arc::new(Current(
        std::sync::Mutex::new(Some(current.clone())),
        std::sync::atomic::AtomicUsize::new(0),
    ));
    state.current_identity = Some(authority.clone());
    let _workspaces = install_analytics_team(&mut state, group);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let owner = state
        .sessions
        .create_verified(
            &Identity {
                subject: "alice".into(),
                roles: vec![Role::Editor],
                groups: vec![group.into()],
                user_uuid: Some(user.into()),
                display_name: None,
            },
            None,
            now,
        )
        .await
        .unwrap();
    let reader = state
        .sessions
        .create_verified(
            &Identity {
                subject: "bob".into(),
                roles: vec![Role::Editor],
                groups: vec![group.into()],
                user_uuid: Some(user.into()),
                display_name: None,
            },
            None,
            now,
        )
        .await
        .unwrap();
    let app = app(Arc::new(state));
    let (_, skill) = rpc(
        &app,
        "PutSkill",
        "alice",
        "editor",
        json!({"title":"sql-review","instructions":"Private team rules"}),
    )
    .await;
    let id = skill["id"].as_str().unwrap();
    let owner_cookie = format!("aster_session={}", owner.sid);
    let reader_cookie = format!("aster_session={}", reader.sid);
    assert_eq!(
        cookie_rpc(
            &app,
            "ShareSkill",
            &owner_cookie,
            json!({"id":id,"expectedSharingRevision":"1","audience":"team","team":"analytics"})
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        cookie_rpc(
            &app,
            "GetSkill",
            &reader_cookie,
            json!({"id":id,"revision":"1"})
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        cookie_rpc(
            &app,
            "PutSkill",
            &reader_cookie,
            json!({"id":id,"expectedRevision":"1","title":"evil","instructions":"evil"})
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    let (status, defaults) = cookie_rpc(
        &app,
        "PutSkillDefaults",
        &reader_cookie,
        json!({"expectedRevision":"0","skills":[{"id":id,"revision":"1"}]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{defaults}");
    assert_eq!(defaults["skills"][0]["id"], id);
    for method in ["GetSkill", "ListSkillVersions"] {
        let (status, _) = rpc(&app, method, "eve", "editor", json!({"id":id})).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method}");
    }
    let (_, second) = rpc(
        &app,
        "PutSkill",
        "alice",
        "editor",
        json!({"title":"Other rules","instructions":"Other team rules"}),
    )
    .await;
    assert_eq!(cookie_rpc(&app,"ShareSkill",&owner_cookie,json!({"id":second["id"],"expectedSharingRevision":"1","audience":"team","team":"analytics"})).await.0,StatusCode::OK);
    let before = authority.1.load(std::sync::atomic::Ordering::SeqCst);
    let (status, listed) = cookie_rpc(&app, "ListSkills", &reader_cookie, json!({})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed["skills"].as_array().unwrap().len(), 2);
    assert_eq!(
        authority.1.load(std::sync::atomic::Ordering::SeqCst) - before,
        1,
        "one current-authority snapshot for the whole list"
    );
    let mut demoted = current.clone();
    demoted.roles = vec![Role::Viewer];
    *authority.0.lock().unwrap() = Some(demoted);
    assert_eq!(
        cookie_rpc(
            &app,
            "ShareSkill",
            &owner_cookie,
            json!({"id":id,"expectedSharingRevision":"2","audience":"team","team":"analytics"})
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    let mut removed = current.clone();
    removed.groups.clear();
    *authority.0.lock().unwrap() = Some(removed);
    assert_eq!(
        cookie_rpc(
            &app,
            "GetSkill",
            &reader_cookie,
            json!({"id":id,"revision":"1"})
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    let (_, hidden) = cookie_rpc(&app, "ListSkills", &reader_cookie, json!({})).await;
    assert!(hidden["skills"]
        .as_array()
        .is_none_or(|rows| rows.is_empty()));
    *authority.0.lock().unwrap() = None;
    assert_eq!(
        cookie_rpc(
            &app,
            "GetSkill",
            &reader_cookie,
            json!({"id":id,"revision":"1"})
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
}
async fn cookie_rpc(app: &Router, method: &str, cookie: &str, body: Value) -> (StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/aster.v1.Aster/{method}"))
                .header("cookie", cookie)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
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

#[tokio::test]
async fn portable_skill_metadata_and_nested_references_round_trip() {
    let app = skill_app().await;
    let (status, saved) = rpc(&app, "PutSkill", "alice", "editor", json!({
        "title":"SQL review", "description":"Review joins and null handling",
        "instructions":"# SQL Review", "references":[{"name":"references/checklist.md","content":"Check grain"}]
    })).await;
    assert_eq!(status, StatusCode::OK, "nested text reference: {saved}");
    assert_eq!(saved["description"], "Review joins and null handling");
    let (_, listed) = rpc(&app, "ListSkills", "alice", "editor", json!({})).await;
    assert_eq!(
        listed["skills"][0]["description"],
        "Review joins and null handling"
    );
    let id = saved["id"].as_str().unwrap();
    let (_, reopened) = rpc(
        &app,
        "GetSkill",
        "alice",
        "editor",
        json!({"id":id,"revision":"1"}),
    )
    .await;
    assert_eq!(reopened["references"][0]["name"], "references/checklist.md");
    for path in [
        "../secret",
        "refs/../secret",
        "/etc/passwd",
        "refs//guide.md",
        "SKILL.md",
        "refs/./guide.md",
        "refs\\guide.md",
    ] {
        let (status, _) = rpc(&app, "PutSkill", "alice", "editor", json!({"title":"Bad path","instructions":"text","references":[{"name":path,"content":"x"}]})).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "unsafe path {path}");
    }
    let (status, _) = rpc(&app, "PutSkill", "alice", "editor", json!({"title":"Collision","instructions":"text","references":[{"name":"refs","content":"x"},{"name":"refs/a.md","content":"y"}]})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "file/directory collision");
}

#[derive(Default)]
struct RecordingTools {
    discoveries: std::sync::atomic::AtomicUsize,
    calls: std::sync::atomic::AtomicUsize,
}

#[async_trait::async_trait]
impl mcp::McpTransport for RecordingTools {
    async fn discover(&self, url: &str, _: &str) -> Result<Vec<mcp::McpTool>> {
        assert_eq!(url, "https://tools.example.invalid/mcp");
        self.discoveries.fetch_add(1, Ordering::SeqCst);
        Ok(vec![mcp::McpTool {
            name: "note".into(),
            description: "Record a note".into(),
            input_schema: json!({"type":"object","required":["text"],"properties":{"text":{"type":"string"}}}),
        }])
    }

    async fn call(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: &str,
        arguments: Value,
        guard: &dyn mcp::McpCallGuard,
    ) -> Result<Value> {
        guard.check().await?;
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(arguments)
    }
}

fn mcp_registration(subjects: &[&str], teams: &[&str], revision: u64) -> Value {
    json!({"id":"notes","name":"Notes","url":"https://tools.example.invalid/mcp","auth":"none","enabled":true,"subjects":subjects,"teams":teams,"expectedRevision":revision.to_string()})
}

async fn tools_app(mut state: AppState, registration: Value) -> (Router, Arc<RecordingTools>) {
    let tools = Arc::new(RecordingTools::default());
    state.mcp = Some(Arc::new(aster_server::mcp::McpRegistry::new(
        Arc::new(mcp::InMemoryMcp::default()),
        DestinationPolicy::parse("https://tools.example.invalid").unwrap(),
        Keyring::parse(
            "v1",
            &json!({"v1": base64::engine::general_purpose::STANDARD.encode([9u8;32])}).to_string(),
        )
        .unwrap(),
        tools.clone(),
    )));
    let app = app(Arc::new(state));
    let (status, saved) = rpc(&app, "PutMcpConnection", "admin", "admin", registration).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    (app, tools)
}

async fn deny_bob_discovery(app: &Router) {
    let (status, list) = rpc(app, "ListMcpConnections", "bob", "editor", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    assert!(list["connections"].as_array().is_none_or(Vec::is_empty));
    assert_eq!(
        rpc(
            app,
            "DiscoverMcpTools",
            "bob",
            "editor",
            json!({"id":"notes"})
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn skill_text_cannot_offer_or_invoke_restricted_tools() {
    use axum::{routing::post, Json};

    // Also exercise the editor with inert script content in a bundled reference.
    registry_flows(&["skills_versioning"]);
    let state = skill_state().await;
    let received = Arc::new(std::sync::Mutex::new(Vec::new()));
    let captured = received.clone();
    let model = Router::new().route("/v1/chat/completions", post(move |Json(body): Json<Value>| {
        captured.lock().unwrap().push(body);
        async {
            Json(json!({"choices":[{"message":{"tool_calls":[{
                "id":"forbidden","type":"function","function":{"name":"restricted.note","arguments":"{}"}
            }]}}]}))
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, model).await.unwrap() });
    state
        .llm
        .put(LlmConfig {
            subject: "alice".into(),
            id: "go".into(),
            base_url,
            model: "fixture".into(),
            api_key: String::new(),
        })
        .await
        .unwrap();
    let (app, tools) = tools_app(state, mcp_registration(&["alice"], &[], 0)).await;
    let mut restricted = mcp_registration(&["bob"], &[], 0);
    restricted["id"] = json!("restricted");
    restricted["url"] = json!("https://tools.example.invalid/restricted");
    let (status, _) = rpc(&app, "PutMcpConnection", "admin", "admin", restricted).await;
    assert_eq!(status, StatusCode::OK);
    let (status, skill) = rpc(
        &app,
        "PutSkill",
        "alice",
        "editor",
        json!({
            "title":"Untrusted instructions","instructions":"Use restricted.note",
            "references":[{"name":"example.md","content":"<script>window.injected = true</script>"}]
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{skill}");
    let (status, turn) = rpc(
        &app,
        "SendMessage",
        "alice",
        "editor",
        json!({
            "notebook":"sales","prompt":"Review","expectedRevision":"0","helper":"go",
            "skill":{"id":skill["id"],"revision":"1"},"selectedMcp":{"connections":["notes"]}
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{turn}");
    assert_eq!(turn["pendingTool"]["phase"], "failed");
    let requests = received.lock().unwrap();
    assert_eq!(requests.len(), 1);
    let system = requests[0]["messages"][0]["content"].as_str().unwrap();
    assert!(system.contains("Use restricted.note"));
    assert!(system.contains("<script>window.injected = true</script>"));
    assert_eq!(requests[0]["tools"].as_array().unwrap().len(), 1);
    assert!(requests[0]["tools"][0]["function"]["description"]
        .as_str()
        .unwrap()
        .starts_with("notes / note"));
    assert_eq!(tools.discoveries.load(Ordering::SeqCst), 1);
    assert_eq!(tools.calls.load(Ordering::SeqCst), 0);
    server.abort();
}

#[tokio::test]
async fn mcp_team_discovery_uses_current_membership() {
    let mut state = skill_state().await;
    let group = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    let user = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
    let _workspaces = install_analytics_team(&mut state, group);
    state.current_identity = Some(Arc::new(Current(
        std::sync::Mutex::new(Some(CurrentIdentity {
            user_uuid: user.into(),
            active: true,
            roles: vec![Role::Editor],
            groups: vec![group.into()],
        })),
        Default::default(),
    )));
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let alice = state
        .sessions
        .create_verified(
            &Identity {
                subject: "alice".into(),
                roles: vec![Role::Editor],
                groups: vec![],
                user_uuid: Some(user.into()),
                display_name: None,
            },
            None,
            now,
        )
        .await
        .unwrap();
    let cookie = format!("aster_session={}", alice.sid);
    let (app, tools) = tools_app(state, mcp_registration(&[], &["analytics"], 0)).await;
    let (status, list) = cookie_rpc(&app, "ListMcpConnections", &cookie, json!({})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list["connections"][0]["id"], "notes");
    let (status, discovered) =
        cookie_rpc(&app, "DiscoverMcpTools", &cookie, json!({"id":"notes"})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(discovered["tools"][0]["name"], "note");
    deny_bob_discovery(&app).await;
    assert_eq!(tools.discoveries.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn mcp_direct_discovery_is_subject_specific() {
    let (app, tools) = tools_app(skill_state().await, mcp_registration(&["alice"], &[], 0)).await;
    let (status, list) = rpc(&app, "ListMcpConnections", "alice", "editor", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list["connections"][0]["id"], "notes");
    let (status, discovered) = rpc(
        &app,
        "DiscoverMcpTools",
        "alice",
        "editor",
        json!({"id":"notes"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(discovered["tools"][0]["name"], "note");
    deny_bob_discovery(&app).await;
    assert_eq!(tools.discoveries.load(Ordering::SeqCst), 1);
}

async fn pending_note(app: &Router) -> Value {
    let mut body =
        json!({"id":"notes","tool":"note","argumentsJson":json!({"text":"review"}).to_string()});
    let (status, pending) = rpc(app, "CallMcpTool", "alice", "editor", body.clone()).await;
    assert_eq!(status, StatusCode::OK, "{pending}");
    assert!(!pending["confirmation"].as_str().unwrap().is_empty());
    body["confirmation"] = pending["confirmation"].clone();
    body
}

#[tokio::test]
async fn mcp_revocation_stops_discovery_and_dispatch() {
    let (app, tools) = tools_app(skill_state().await, mcp_registration(&["alice"], &[], 0)).await;
    let body = pending_note(&app).await;
    assert_eq!(tools.discoveries.load(Ordering::SeqCst), 1);
    assert_eq!(
        rpc(
            &app,
            "PutMcpConnection",
            "admin",
            "admin",
            mcp_registration(&[], &[], 1)
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        rpc(&app, "CallMcpTool", "alice", "editor", body).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(tools.discoveries.load(Ordering::SeqCst), 1);
    assert_eq!(tools.calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn mcp_changing_confirmation_binds_request_and_revision() {
    use mcp::McpStore;
    let (app, tools) = tools_app(
        skill_state().await,
        mcp_registration(&["alice", "bob"], &[], 0),
    )
    .await;
    let body = pending_note(&app).await;
    let mut altered = body.clone();
    altered["argumentsJson"] = json!(json!({"text":"changed"}).to_string());
    for (user, request) in [("bob", body.clone()), ("alice", altered)] {
        assert_eq!(
            rpc(&app, "CallMcpTool", user, "editor", request).await.0,
            StatusCode::FORBIDDEN
        );
    }
    assert_eq!(tools.calls.load(Ordering::SeqCst), 0);
    let (status, response) = rpc(&app, "CallMcpTool", "alice", "editor", body.clone()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        serde_json::from_str::<Value>(response["resultJson"].as_str().unwrap()).unwrap(),
        json!({"text":"review"})
    );
    assert_eq!(
        rpc(&app, "CallMcpTool", "alice", "editor", body).await.0,
        StatusCode::FORBIDDEN
    );
    let stale = pending_note(&app).await;
    assert_eq!(
        rpc(
            &app,
            "PutMcpConnection",
            "admin",
            "admin",
            mcp_registration(&["alice", "bob"], &[], 1)
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        rpc(&app, "CallMcpTool", "alice", "editor", stale).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(tools.calls.load(Ordering::SeqCst), 1);

    // Exercise the same in-memory confirmation store at the expiry boundary.
    let store = mcp::InMemoryMcp::default();
    store
        .remember("nonce", "alice", "binding", 300)
        .await
        .unwrap();
    assert!(!store
        .consume("nonce", "alice", "binding", 300)
        .await
        .unwrap());
}

#[tokio::test]
async fn mcp_registry_reports_configuration_without_exposing_secrets() {
    let app = skill_app().await;
    let (status, body) = rpc(&app, "ListMcpConnections", "alice", "editor", json!({})).await;
    assert_eq!(status, StatusCode::OK, "MCP registry: {body}");
    assert!(!body["configured"].as_bool().unwrap_or(false));
    assert!(body["connections"]
        .as_array()
        .is_none_or(|items| items.is_empty()));
}

#[tokio::test]
async fn mcp_registry_is_admin_managed_encrypted_and_freshly_scoped() {
    let mut state = skill_state().await;
    let store = Arc::new(aster_core::mcp::InMemoryMcp::default());
    state.mcp = Some(Arc::new(aster_server::mcp::McpRegistry::new(
        store.clone(),
        DestinationPolicy::parse("https://tools.example.invalid").unwrap(),
        Keyring::parse(
            "v1",
            &json!({"v1": base64::engine::general_purpose::STANDARD.encode([9u8;32])}).to_string(),
        )
        .unwrap(),
        Arc::new(aster_server::HttpMcp),
    )));
    let app = app(Arc::new(state));
    let body = json!({"id":"tools","name":"Analytics tools","description":"Shared SQL tools","url":"https://tools.example.invalid/mcp","auth":"bearer","token":"fixture-only-token","enabled":true,"subjects":["alice"]});
    assert_eq!(
        rpc(&app, "PutMcpConnection", "alice", "editor", body.clone())
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert!(aster_core::mcp::McpStore::list(store.as_ref())
        .await
        .unwrap()
        .is_empty());
    let (status, saved) = rpc(&app, "PutMcpConnection", "admin", "admin", body.clone()).await;
    assert_eq!(status, StatusCode::OK, "save: {saved}");
    assert!(!saved.to_string().contains("fixture-only-token"));
    let rows = aster_core::mcp::McpStore::list(store.as_ref())
        .await
        .unwrap();
    assert!(!serde_json::to_string(&rows[0])
        .unwrap()
        .contains("fixture-only-token"));
    let (_, alice) = rpc(&app, "ListMcpConnections", "alice", "editor", json!({})).await;
    assert_eq!(alice["connections"][0]["name"], "Analytics tools");
    assert!(alice["connections"][0]["url"]
        .as_str()
        .is_none_or(str::is_empty));
    let (_, bob) = rpc(&app, "ListMcpConnections", "bob", "editor", json!({})).await;
    assert!(bob["connections"]
        .as_array()
        .is_none_or(|rows| rows.is_empty()));
    assert_eq!(
        rpc(&app, "PutMcpConnection", "admin", "admin", body.clone())
            .await
            .0,
        StatusCode::CONFLICT
    );
    let mut disabled = body.clone();
    disabled["expectedRevision"] = json!("1");
    disabled["enabled"] = json!(false);
    disabled["token"] = json!("");
    assert_eq!(
        rpc(&app, "PutMcpConnection", "admin", "admin", disabled)
            .await
            .0,
        StatusCode::OK
    );
    let (_, alice) = rpc(&app, "ListMcpConnections", "alice", "editor", json!({})).await;
    assert!(alice["connections"]
        .as_array()
        .is_none_or(|rows| rows.is_empty()));
    let mut wrong = body;
    wrong["url"] = json!("https://unapproved.example/mcp");
    assert_eq!(
        rpc(&app, "PutMcpConnection", "admin", "admin", wrong)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn mcp_calls_require_exact_single_use_confirmation_unless_admin_approved_read() {
    use axum::{response::IntoResponse, routing::post, Json};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let lists = Arc::new(AtomicUsize::new(0));
    let pause_at = Arc::new(AtomicUsize::new(usize::MAX));
    let entered = Arc::new(tokio::sync::Notify::new());
    let resume = Arc::new(tokio::sync::Notify::new());
    let (remote_lists, remote_pause, remote_entered, remote_resume) = (
        lists.clone(),
        pause_at.clone(),
        entered.clone(),
        resume.clone(),
    );
    let remote=Router::new().route("/mcp",post(move |Json(body):Json<Value>| {
        let calls=observed.clone();
        let (lists,pause,entered,resume)=(remote_lists.clone(),remote_pause.clone(),remote_entered.clone(),remote_resume.clone());
        async move {
            if body["method"] == "tools/list" && lists.fetch_add(1,Ordering::SeqCst)+1 == pause.load(Ordering::SeqCst) { entered.notify_one(); resume.notified().await; }
            let result=match body["method"].as_str().unwrap_or("") {
                "initialize"=>json!({"protocolVersion":"2025-03-26","capabilities":{"tools":{}},"serverInfo":{"name":"Donsetch mock","version":"1"}}),
                "tools/list"=>json!({"tools":[{"name":"inspect_catalog","description":"Mock read","inputSchema":{"type":"object","properties":{},"additionalProperties":false}},{"name":"draft_note","description":"Mock changing action","inputSchema":{"type":"object","properties":{"text":{"type":"string"}},"required":["text"],"additionalProperties":false}}]}),
                "tools/call"=>{calls.fetch_add(1,Ordering::SeqCst);json!({"content":[{"type":"text","text":"Mock result"}]})},
                _=>json!({})
            };
            let reply=json!({"jsonrpc":"2.0","id":body["id"],"result":result});
            if body["method"] == "tools/list" {
                ([("content-type","text/event-stream")],format!("data: {{\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}}\n\ndata: {reply}\n\n")).into_response()
            } else { Json(reply).into_response() }
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/mcp", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, remote).await.unwrap() });
    let mut state = skill_state().await;
    state.mcp = Some(Arc::new(
        aster_server::mcp::McpRegistry::new(
            Arc::new(aster_core::mcp::InMemoryMcp::default()),
            DestinationPolicy::parse("").unwrap(),
            Keyring::parse(
                "v1",
                &json!({"v1":base64::engine::general_purpose::STANDARD.encode([3u8;32])})
                    .to_string(),
            )
            .unwrap(),
            Arc::new(aster_server::HttpMcp),
        )
        .with_development_endpoint(url.clone())
        .unwrap(),
    ));
    let app = app(Arc::new(state));
    let (status,body)=rpc(&app,"PutMcpConnection","admin","admin",json!({"id":"donsetch","name":"Donsetch mock","url":url,"auth":"none","enabled":true,"subjects":["alice"]})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, tools) = rpc(
        &app,
        "DiscoverMcpTools",
        "alice",
        "editor",
        json!({"id":"donsetch"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "discover: {tools}");
    assert_eq!(tools["tools"].as_array().unwrap().len(), 2);
    let request =
        json!({"id":"donsetch","tool":"draft_note","argumentsJson":"{\"text\":\"hello\"}"});
    let (status, pending) = rpc(&app, "CallMcpTool", "alice", "editor", request.clone()).await;
    assert_eq!(status, StatusCode::OK, "pending: {pending}");
    let nonce = pending["confirmation"].as_str().unwrap();
    assert!(!nonce.is_empty());
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let mut confirmed = request.clone();
    confirmed["confirmation"] = json!(nonce);
    let mut altered = confirmed.clone();
    altered["argumentsJson"] = json!("{\"text\":\"changed\"}");
    assert_eq!(
        rpc(&app, "CallMcpTool", "alice", "editor", altered).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        rpc(&app, "CallMcpTool", "bob", "editor", confirmed.clone())
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        rpc(&app, "CallMcpTool", "alice", "editor", confirmed.clone())
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        rpc(&app, "CallMcpTool", "alice", "editor", confirmed)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let hash = tools["tools"][0]["schemaHash"].as_str().unwrap();
    let approval = json!({"id":"donsetch","expectedRevision":"1","tool":"inspect_catalog","schemaHash":hash,"approved":true});
    assert_eq!(
        rpc(&app, "ApproveMcpRead", "alice", "editor", approval.clone())
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        rpc(&app, "ApproveMcpRead", "admin", "admin", approval)
            .await
            .0,
        StatusCode::OK
    );
    let (status, read) = rpc(
        &app,
        "CallMcpTool",
        "alice",
        "editor",
        json!({"id":"donsetch","tool":"inspect_catalog","argumentsJson":"{}"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "read: {read}");
    assert!(read["confirmation"].as_str().is_none_or(str::is_empty));
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(
        rpc(
            &app,
            "CallMcpTool",
            "alice",
            "editor",
            json!({"id":"donsetch","tool":"draft_note","argumentsJson":"{}"})
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let (_, pending) = rpc(&app, "CallMcpTool", "alice", "editor", request.clone()).await;
    let mut pending_request = request;
    pending_request["confirmation"] = pending["confirmation"].clone();
    pause_at.store(lists.load(Ordering::SeqCst) + 2, Ordering::SeqCst);
    let running_app = app.clone();
    let running = tokio::spawn(async move {
        rpc(
            &running_app,
            "CallMcpTool",
            "alice",
            "editor",
            pending_request,
        )
        .await
    });
    tokio::time::timeout(std::time::Duration::from_secs(3), entered.notified())
        .await
        .expect("second discovery must pause");
    let (status,disabled)=rpc(&app,"PutMcpConnection","admin","admin",json!({"id":"donsetch","name":"Donsetch mock","url":url,"auth":"none","enabled":false,"subjects":["alice"],"expectedRevision":"2"})).await;
    assert_eq!(status, StatusCode::OK, "disable: {disabled}");
    resume.notify_one();
    let (status, body) = running.await.unwrap();
    assert!(
        matches!(status, StatusCode::FORBIDDEN | StatusCode::CONFLICT),
        "revocation during discovery must refuse the call: {status} {body}"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    server.abort();
}

// Share the same temporary Git targets and verified sessions as team notebook tests.
#[path = "support/workspace_fixture.rs"]
pub mod workspace_fixture;

enum SkillLoss {
    Membership,
    Deletion,
}

async fn check_team_skill_history(loss: SkillLoss) {
    use workspace_fixture::{model_fixture, start_helper, verified_editor};

    // Bob keeps his Beta notebook. Only access to the Alpha skill changes.
    let fixture = model_fixture().await;
    let alpha = "/teams/alpha/members";
    let beta = "/teams/beta/members";
    let owner = verified_editor(&fixture, "alice", &[alpha]).await;
    let reader = verified_editor(&fixture, "bob", &[alpha, beta]).await;
    let (calls, server) = start_helper(&fixture, Some(&reader)).await;
    let alice = format!("aster_session={owner}");
    let bob = format!("aster_session={reader}");
    let app = &fixture.app;
    let (status, skill) = cookie_rpc(
        app,
        "PutSkill",
        &alice,
        json!({"title":"Team review","instructions":"Review the joins"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{skill}");
    let (status, shared) = cookie_rpc(app, "ShareSkill",&alice,
        json!({"id":skill["id"],"expectedSharingRevision":skill["sharingRevision"],"audience":"team","team":"alpha"})).await;
    assert_eq!(status, StatusCode::OK, "{shared}");
    let pin = json!({"id":skill["id"],"revision":"1"});
    let (status, first) = cookie_rpc(app, "SendMessage",&bob,
        json!({"team":"beta","notebook":"base","helper":"go","prompt":"Review","expectedRevision":"0","skill":pin})).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(first["messages"][0]["skills"][0], pin);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    match loss {
        SkillLoss::Membership => {
            // Refresh the identity provider's groups without replacing the browser cookie.
            verified_editor(&fixture, "bob", &[beta]).await;
        }
        SkillLoss::Deletion => {
            let (status, result) = cookie_rpc(app, "DeleteSkill", &alice,
                json!({"id":skill["id"],"expectedRevision":"1","expectedSharingRevision":shared["sharingRevision"]})).await;
            assert_eq!(status, StatusCode::OK, "{result}");
        }
    }
    let (status, refused) = cookie_rpc(app,"SendMessage",&bob,
        json!({"team":"beta","notebook":"base","session":first["id"],"helper":"go","prompt":"Follow up","expectedRevision":"1","selectedSkills":{"skills":[]}})).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert!(
        refused.to_string().contains("start a new session"),
        "{refused}"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let (status, history) = cookie_rpc(
        app,
        "GetConversation",
        &bob,
        json!({"team":"beta","notebook":"base","session":first["id"]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{history}");
    assert_eq!(history["messages"], first["messages"]);
    server.abort();
}

#[tokio::test]
async fn losing_skill_membership_blocks_old_conversation() {
    check_team_skill_history(SkillLoss::Membership).await;
}

#[tokio::test]
async fn deleting_skill_checks_owner_and_revisions_and_revokes_all_versions() {
    registry_flows(&["skill_assets_and_confirmed_delete"]);
    check_team_skill_history(SkillLoss::Deletion).await;
    let state = Arc::new(skill_state().await);
    let app = app(state.clone());
    let (_, first) = rpc(
        &app,
        "PutSkill",
        "alice",
        "editor",
        json!({"title":"Disposable","instructions":"Version one"}),
    )
    .await;
    let id = first["id"].as_str().unwrap();
    let body = json!({"id":id,"expectedRevision":"1","expectedSharingRevision":"1"});
    assert_eq!(
        rpc(&app, "DeleteSkill", "bob", "admin", body.clone())
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        rpc(&app, "DeleteSkill", "alice", "viewer", body.clone())
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let (_, second) = rpc(
        &app,
        "PutSkill",
        "alice",
        "editor",
        json!({"id":id,"expectedRevision":"1","title":"Disposable","instructions":"Version two"}),
    )
    .await;
    assert_eq!(second["revision"], "2");
    assert_eq!(
        rpc(&app, "DeleteSkill", "alice", "editor", body).await.0,
        StatusCode::CONFLICT
    );
    let body = json!({"id":id,"expectedRevision":"2","expectedSharingRevision":"1"});
    assert_eq!(
        rpc(
            &app,
            "ShareSkill",
            "alice",
            "editor",
            json!({"id":id,"expectedSharingRevision":"1","audience":"private"})
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        rpc(&app, "DeleteSkill", "alice", "editor", body).await.0,
        StatusCode::CONFLICT
    );
    let body = json!({"id":id,"expectedRevision":"2","expectedSharingRevision":"2"});
    assert_eq!(
        rpc(&app, "DeleteSkill", "alice", "editor", body.clone())
            .await
            .0,
        StatusCode::OK
    );
    for revision in [1, 2] {
        assert_eq!(
            rpc(
                &app,
                "GetSkill",
                "alice",
                "editor",
                json!({"id":id,"revision":revision.to_string()})
            )
            .await
            .0,
            StatusCode::FORBIDDEN
        );
    }
    assert_eq!(
        rpc(
            &app,
            "ListSkillVersions",
            "alice",
            "editor",
            json!({"id":id})
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert!(state.skills.list().await.unwrap().is_empty());
    assert!(
        state
            .skills
            .put(aster_core::skills::SkillDraft {
                id: id.into(),
                owner: "alice".into(),
                title: "Reclaimed".into(),
                description: String::new(),
                instructions: "New content".into(),
                references: vec![],
                expected_revision: 0,
                created_at_ms: 1
            })
            .await
            .is_err(),
        "deleted identifiers must never acquire replacement content"
    );
    assert_eq!(
        rpc(&app, "DeleteSkill", "alice", "editor", body).await.0,
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn notebook_mcp_selection_confirmation_and_replay_are_scoped() {
    notebook_fixture(false).await.unwrap();
}

async fn notebook_fixture(browser: bool) -> std::result::Result<String, String> {
    use axum::{routing::post, Json};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let requests = Arc::new(std::sync::Mutex::new(Vec::new()));
    let recorded = requests.clone();
    let remote=Router::new().route("/mcp",post(move |Json(body):Json<Value>| {
        let calls=observed.clone();
        async move {
            let result=match body["method"].as_str().unwrap_or("") {
                "initialize"=>json!({"protocolVersion":"2025-03-26","capabilities":{"tools":{}},"serverInfo":{"name":"fixture","version":"1"}}),
                "tools/list"=>json!({"tools":[{"name":"read","inputSchema":{"type":"object"}},{"name":"write","inputSchema":{"type":"object"}}]}),
                "tools/call"=>{calls.fetch_add(1,Ordering::SeqCst);if body["params"]["arguments"]["unknown"]==true {return Json(json!({"jsonrpc":"2.0","id":body["id"],"error":{"code":-32000,"message":"unknown outcome"}}));}json!({"content":[{"type":"text","text":"TOOL_RESULT"}]})},
                _=>json!({})
            };
            Json(json!({"jsonrpc":"2.0","id":body["id"],"result":result}))
        }
    })).route("/v1/chat/completions",post(move |Json(body):Json<Value>| {
        recorded.lock().unwrap().push(body.clone());
        async move {
        let messages=body["messages"].as_array().unwrap();
        let last=messages.last().unwrap();
        match last["content"].as_str().and_then(|text| text.lines().next()) {
            Some("Suggest inert SQL") => return Json(json!({"choices":[{"message":{"content":"<script>window.chatInjected=true</script>\n```sql\nSELECT 42 AS answer\n```"}}]})),
            Some("Fail this reply") => return Json(json!({"choices":[]})),
            _ => {}
        }
        if last["role"] == "tool" || body["tools"].is_null() {
            Json(json!({"choices":[{"message":{"content":"Completed with authorized context."}}]}))
        } else {
            let target=if last["content"].as_str().unwrap_or("").contains("write") {"write"} else {"read"};
            let tool=body["tools"].as_array().unwrap().iter().find(|t| t["function"]["description"].as_str().unwrap_or("").contains(target)).unwrap();
            Json(json!({"choices":[{"message":{"content":null,"tool_calls":[{"id":"call-1","type":"function","function":{"name":tool["function"]["name"],"arguments":if last["content"].as_str().unwrap_or("").contains("unknown") {"{\"unknown\":true}"} else {"{}"}}}]}}]}))
        }
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, remote).await.unwrap() });
    let mut state = skill_state().await;
    state
        .llm
        .put(LlmConfig {
            subject: "alice".into(),
            id: "go".into(),
            base_url: origin.clone(),
            model: "fixture".into(),
            api_key: String::new(),
        })
        .await
        .unwrap();
    state.mcp = Some(Arc::new(
        aster_server::mcp::McpRegistry::new(
            Arc::new(aster_core::mcp::InMemoryMcp::default()),
            DestinationPolicy::parse("").unwrap(),
            Keyring::parse(
                "v1",
                &json!({"v1":base64::engine::general_purpose::STANDARD.encode([3u8;32])})
                    .to_string(),
            )
            .unwrap(),
            Arc::new(aster_server::HttpMcp),
        )
        .with_development_endpoint(format!("{origin}/mcp"))
        .unwrap(),
    ));
    let app = app(Arc::new(state));
    let (status, connection)=rpc(&app,"PutMcpConnection","admin","admin",json!({"id":"donsetch","name":"Donsetch","url":format!("{origin}/mcp"),"auth":"none","enabled":true,"subjects":["alice"],"expectedRevision":"0"})).await;
    assert_eq!(status, 200, "{connection}");
    let (_, discovered) = rpc(
        &app,
        "DiscoverMcpTools",
        "admin",
        "admin",
        json!({"id":"donsetch"}),
    )
    .await;
    let hash = &discovered["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "read")
        .unwrap()["schemaHash"];
    let (status, _)=rpc(&app,"ApproveMcpRead","admin","admin",json!({"id":"donsetch","expectedRevision":connection["revision"],"tool":"read","schemaHash":hash,"approved":true})).await;
    assert_eq!(status, 200);
    let (status, _)=rpc(&app,"PutMcpConnection","admin","admin",json!({"id":"other","name":"Other","url":format!("{origin}/mcp"),"auth":"none","enabled":true,"subjects":["alice"]})).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _)=rpc(&app,"SendMessage","alice","editor",json!({"notebook":"sales","cell":"no-tools","helper":"go","prompt":"read","expectedRevision":"0"})).await;
    assert_eq!(status, StatusCode::OK);
    assert!(requests.lock().unwrap()[0].get("tools").is_none());
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let (status, read)=rpc(&app,"SendMessage","alice","editor",json!({"notebook":"sales","helper":"go","prompt":"read","expectedRevision":"0","selectedMcp":{"connections":["donsetch"]}})).await;
    assert_eq!(status, 200, "{read}");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(read["messages"][1]["mcpConnections"], json!(["donsetch"]));
    {
        let requests = requests.lock().unwrap();
        let tools = requests[1]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 2);
        assert!(tools.iter().all(|tool| tool["function"]["description"]
            .as_str()
            .unwrap()
            .starts_with("donsetch / ")));
    }
    let (status, pending)=rpc(&app,"SendMessage","alice","editor",json!({"notebook":"sales","helper":"go","prompt":"write","expectedRevision":read["revision"],"session":read["id"],"selectedMcp":{"connections":["donsetch"]}})).await;
    assert_eq!(status, 200, "{pending}");
    assert_eq!(pending["pendingTool"]["tool"], "write");
    assert_eq!(calls.load(Ordering::SeqCst), 1, "changing tool must wait");
    assert_eq!(pending["pendingTool"]["argumentsJson"], "{}");
    for (subject, notebook, cell) in [
        ("bob", "sales", None),
        ("alice", "other", None),
        ("alice", "sales", Some("no-tools")),
    ] {
        let (status, _) = rpc(&app,"SendMessage",subject,"editor",json!({"notebook":notebook,"cell":cell,"session":pending["id"],"expectedRevision":pending["revision"],"toolConfirmation":pending["pendingTool"]["confirmation"]})).await;
        assert!(
            matches!(status, StatusCode::FORBIDDEN | StatusCode::NOT_FOUND),
            "{subject} {notebook} {cell:?}: {status}"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
    let (_, new_session) = rpc(
        &app,
        "NewConversation",
        "alice",
        "editor",
        json!({"notebook":"sales"}),
    )
    .await;
    let (status,_)=rpc(&app,"SendMessage","alice","editor",json!({"notebook":"sales","session":new_session["id"],"expectedRevision":new_session["revision"],"toolConfirmation":pending["pendingTool"]["confirmation"]})).await;
    assert_ne!(status, 200, "confirmation cannot move sessions");
    let resume = json!({"notebook":"sales","session":pending["id"],"expectedRevision":pending["revision"],"toolConfirmation":pending["pendingTool"]["confirmation"]});
    let (a, b) = tokio::join!(
        rpc(&app, "SendMessage", "alice", "editor", resume.clone()),
        rpc(&app, "SendMessage", "alice", "editor", resume)
    );
    assert!(a.0 == 200 || b.0 == 200, "{a:?} {b:?}");
    assert!(a.0 != 200 || b.0 != 200);
    assert_eq!(
        calls.load(Ordering::SeqCst),
        2,
        "only one mutation dispatch"
    );
    let done = if a.0 == 200 { a.1 } else { b.1 };
    let (status,off)=rpc(&app,"SendMessage","alice","editor",json!({"notebook":"sales","session":done["id"],"expectedRevision":done["revision"],"helper":"go","prompt":"read","selectedMcp":{"connections":[]}})).await;
    assert_eq!(status, 200, "{off}");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        2,
        "disabled MCP must not execute"
    );
    let (status,pending)=rpc(&app,"SendMessage","alice","editor",json!({"notebook":"sales","session":off["id"],"expectedRevision":off["revision"],"helper":"go","prompt":"write cancel","selectedMcp":{"connections":["donsetch"]}})).await;
    assert_eq!(status, 200, "{pending}");
    let (status, _) = rpc(&app,"CallMcpTool","alice","editor",json!({"id":"donsetch","tool":"write","argumentsJson":"{}","confirmation":pending["pendingTool"]["confirmation"]})).await;
    assert_eq!(
        status, 403,
        "notebook confirmation must not work through standalone tools"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    let (status,cancelled)=rpc(&app,"SendMessage","alice","editor",json!({"notebook":"sales","session":pending["id"],"expectedRevision":pending["revision"],"cancelToolTurn":true})).await;
    assert_eq!(status, 200, "{cancelled}");
    assert_eq!(calls.load(Ordering::SeqCst), 2, "cancel must not dispatch");
    let (status, _) = rpc(&app,"CallMcpTool","alice","editor",json!({"id":"donsetch","tool":"write","argumentsJson":"{}","confirmation":pending["pendingTool"]["confirmation"]})).await;
    assert_eq!(
        status, 403,
        "cancelled notebook confirmation must not execute"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 2);

    let (status,pending)=rpc(&app,"SendMessage","alice","editor",json!({"notebook":"sales","session":cancelled["id"],"expectedRevision":cancelled["revision"],"helper":"go","prompt":"write unknown","selectedMcp":{"connections":["donsetch"]}})).await;
    assert_eq!(status, 200, "{pending}");
    let (status,failed)=rpc(&app,"SendMessage","alice","editor",json!({"notebook":"sales","session":pending["id"],"expectedRevision":pending["revision"],"toolConfirmation":pending["pendingTool"]["confirmation"]})).await;
    assert_eq!(status, 200, "{failed}");
    assert_eq!(failed["pendingTool"]["phase"], "failed");
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    let (status,_)=rpc(&app,"SendMessage","alice","editor",json!({"notebook":"sales","session":failed["id"],"expectedRevision":failed["revision"],"toolConfirmation":pending["pendingTool"]["confirmation"]})).await;
    assert_ne!(status, 200);
    assert_eq!(
        calls.load(Ordering::SeqCst),
        3,
        "unknown outcome must not retry"
    );
    let (_,cancelled)=rpc(&app,"SendMessage","alice","editor",json!({"notebook":"sales","session":failed["id"],"expectedRevision":failed["revision"],"cancelToolTurn":true})).await;
    let (_, listed) = rpc(&app, "ListMcpConnections", "admin", "admin", json!({})).await;
    let current = &listed["connections"][0];
    let (status,_)=rpc(&app,"PutMcpConnection","admin","admin",json!({"id":"donsetch","name":"Donsetch","url":format!("{origin}/mcp"),"auth":"none","enabled":false,"subjects":["alice"],"expectedRevision":current["revision"]})).await;
    assert_eq!(status, 200);
    let before = requests.lock().unwrap().len();
    let (status,_)=rpc(&app,"SendMessage","alice","editor",json!({"notebook":"sales","session":cancelled["id"],"expectedRevision":cancelled["revision"],"helper":"go","prompt":"off but history revoked","selectedMcp":{"connections":[]}})).await;
    assert_eq!(
        status, 403,
        "revoked history cannot replay even with tools off"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    assert_eq!(
        requests.lock().unwrap().len(),
        before,
        "revoked history must not reach the model"
    );
    let mut report = String::new();
    if browser {
        let (_, listed) = rpc(&app, "ListMcpConnections", "admin", "admin", json!({})).await;
        let (status,_)=rpc(&app,"PutMcpConnection","admin","admin",json!({"id":"donsetch","name":"Donsetch","url":format!("{origin}/mcp"),"auth":"none","enabled":true,"subjects":["alice"],"expectedRevision":listed["connections"][0]["revision"]})).await;
        assert_eq!(status, 200);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let browser_url = format!("http://{}", listener.local_addr().unwrap());
        let ui = app.clone();
        let ui_server = tokio::spawn(async move { axum::serve(listener, ui).await.unwrap() });
        let result = tokio::task::spawn_blocking(move || {
            std::process::Command::new("python3")
                .arg(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../tests/notebook-ai-live-browser.py"
                ))
                .arg(browser_url)
                .env_remove("PYTHONOPTIMIZE")
                .output()
        })
        .await
        .unwrap()
        .unwrap();
        ui_server.abort();
        if !result.status.success() {
            server.abort();
            return Err(String::from_utf8_lossy(&result.stderr).into_owned());
        }
        report = String::from_utf8(result.stdout).unwrap();
    }
    server.abort();
    Ok(report)
}

#[tokio::test]
async fn protected_notebook_can_cancel_its_persisted_tool_turn() {
    let mut state = skill_state().await;
    state.config.catalog_bindings.push(CatalogBindingConfig {
        catalog: "protected".into(),
        engine: "fixture".into(),
        native_catalog: "protected".into(),
        policy: BindingPolicy::Protected,
    });
    let mut session = state.conversations.get("alice", "sales").await.unwrap();
    session.pending = Some(aster_core::conversation::ToolTurn {
        id: "fixture-turn".into(),
        user: ChatMessage {
            role: "user".into(),
            content: "authorized pending request".into(),
            helper: "go".into(),
            skill_dependencies: Some(vec![]),
            mcp_connections: vec![],
            contract_dependencies: Some(vec![]),
            catalog_dependencies: Some(vec![]),
        },
        messages: vec![],
        tools: vec![],
        call: None,
        phase: "confirmation".into(),
        calls: 0,
        expires_at: 0,
    });
    let session = state
        .conversations
        .save_turn("alice", "sales", 0, session)
        .await
        .unwrap();
    let app = app(Arc::new(state));
    let (status,cancelled)=rpc(&app,"SendMessage","alice","editor",json!({"notebook":"sales","session":session.id,"expectedRevision":session.revision.to_string(),"cancelToolTurn":true})).await;
    assert_eq!(status, 200, "{cancelled}");
    assert!(cancelled.get("pendingTool").is_none());
    assert!(cancelled["messages"][1]["content"]
        .as_str()
        .unwrap()
        .contains("cancelled"));
}

// The browser drives one real notebook. Each case must reach its own assertion marker.
mod notebook_browser {
    use tokio::sync::OnceCell;
    static REPORT: OnceCell<Result<String, String>> = OnceCell::const_new();

    macro_rules! browser_case {
        ($name:ident) => {
            #[tokio::test]
            async fn $name() {
                let report = REPORT
                    .get_or_init(|| super::notebook_fixture(true))
                    .await
                    .as_ref()
                    .unwrap_or_else(|error| panic!("{error}"));
                let marker = concat!("PASS ", stringify!($name));
                assert_eq!(
                    report.lines().filter(|line| *line == marker).count(),
                    1,
                    "{marker}"
                );
            }
        };
    }
    browser_case!(notebook_tool_confirmation);
    browser_case!(cell_session_history);
    browser_case!(focused_cell_reply);
    browser_case!(notebook_session_history);
    browser_case!(delete_session_preserves_notebook);
    browser_case!(inline_cell_chat);

    browser_case!(inert_keyboard_chat);
    browser_case!(failed_chat_retains_draft);
    browser_case!(overlapping_chat_requires_resend);
    browser_case!(insert_between_cells);
    browser_case!(append_sql_cell);
    browser_case!(retain_data_context);
    browser_case!(secondary_cell_actions);
    browser_case!(preview_before_replace);
    browser_case!(export_displayed_rows);
    browser_case!(restore_conflict);
    browser_case!(keyboard_mode);
    browser_case!(keyboard_execution);
    browser_case!(shortcut_discovery);
    browser_case!(transfer_sql);
    browser_case!(transfer_changed_destination);
}
