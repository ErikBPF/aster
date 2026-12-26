use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use aster_core::*;
use aster_server::{
    app, AppState, GitNotebookStore, Metrics, TeamGitTargets, TeamPolicy, TeamWorkspaces,
};
use axum::body::Body;
use axum::http::{Request, Response, StatusCode};
use axum::Router;
use serde_json::json;
use tower::ServiceExt;

struct WorkspaceQueryEngine(EngineInfo);
#[async_trait::async_trait]
impl QueryEngine for WorkspaceQueryEngine {
    fn info(&self) -> &EngineInfo {
        &self.0
    }
    async fn health(&self) -> Health {
        Health::Healthy
    }
    async fn execute(&self, request: QueryRequest) -> Result<QueryResult> {
        Ok(QueryResult {
            columns: vec![Column {
                name: "sql".into(),
                data_type: "varchar".into(),
            }],
            rows: vec![vec![json!(request.sql)]],
            truncated: false,
        })
    }
}
struct WorkspaceCatalog(CatalogId);
#[async_trait::async_trait]
impl Catalog for WorkspaceCatalog {
    fn id(&self) -> &CatalogId {
        &self.0
    }
    fn kind(&self) -> &str {
        "fixture"
    }
    async fn health(&self) -> Health {
        Health::Healthy
    }
    async fn list_namespaces(&self) -> Result<Vec<Namespace>> {
        Ok(vec![Namespace {
            name: "default".into(),
            segments: vec![],
        }])
    }
    async fn list_tables(&self, namespace: &str) -> Result<Vec<TableRef>> {
        Ok(vec![TableRef {
            namespace: namespace.into(),
            namespace_segments: vec![namespace.into()],
            name: "sample_orders".into(),
        }])
    }
    async fn table_schema(&self, table: &TableRef) -> Result<TableSchema> {
        Ok(TableSchema {
            table: table.clone(),
            columns: vec![
                aster_core::ColumnSchema {
                    nullable: false,
                    name: "order_id".into(),
                    data_type: "bigint".into(),
                },
                aster_core::ColumnSchema {
                    nullable: true,
                    name: "total".into(),
                    data_type: "double".into(),
                },
            ],
        })
    }
}

pub struct Fixture {
    pub temp: tempfile::TempDir,
    pub app: Router,
    llm: Arc<InMemoryLlm>,
    pub user_state: Arc<InMemoryUserState>,
    pub dir: PathBuf,
    pub root: PathBuf,
    pub policies: HashMap<String, TeamPolicy>,
    pub workspaces: Arc<TeamWorkspaces>,
    pub sessions: Arc<InMemorySessions>,
    pub _legacy: GitNotebookStore,
    pub owners: Arc<InMemoryNotebookOwners>,
    pub model_identity: Option<Arc<ModelIdentity>>,
}

pub async fn fixture() -> Fixture {
    fixture_with_current(None).await
}

pub async fn fixture_with_current(
    current_identity: Option<Arc<dyn CurrentIdentityProvider>>,
) -> Fixture {
    fixture_with_services(current_identity, None).await
}

pub async fn fixture_with_services(
    current_identity: Option<Arc<dyn CurrentIdentityProvider>>,
    team_git_targets: Option<Arc<TeamGitTargets>>,
) -> Fixture {
    fixture_with_combined_services(current_identity, team_git_targets, None, None).await
}

pub async fn fixture_with_model_services(
    current_identity: Option<Arc<dyn CurrentIdentityProvider>>,
    team_git_targets: Option<Arc<TeamGitTargets>>,
    model_identity: Option<Arc<ModelIdentity>>,
) -> Fixture {
    fixture_with_combined_services(current_identity, team_git_targets, None, model_identity).await
}

pub async fn fixture_with_combined_services(
    current_identity: Option<Arc<dyn CurrentIdentityProvider>>,
    team_git_targets: Option<Arc<TeamGitTargets>>,
    durable_workspaces: Option<Arc<aster_server::workspace::Workspaces>>,
    model_identity: Option<Arc<ModelIdentity>>,
) -> Fixture {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().to_owned();
    let dir = root.join("legacy");
    let legacy = GitNotebookStore::open(&dir, "legacy").unwrap();
    let alpha_repo = bare_repository(&root, "alpha", "main", "SELECT 101");
    let alpha_next_repo = bare_repository(&root, "alpha-next", "trunk", "SELECT 303");
    let beta_repo = bare_repository(&root, "beta", "stable", "SELECT 202");
    let policies = HashMap::from([
        (
            "alpha".to_owned(),
            TeamPolicy {
                member_claim: "/teams/alpha/members".into(),
                maintainer_claim: "/teams/alpha/maintainers".into(),
                allowed_repositories: HashSet::from([
                    "example/alpha".into(),
                    "example/alpha-next".into(),
                ]),
                local_repositories: HashMap::from([
                    ("example/alpha".into(), alpha_repo),
                    ("example/alpha-next".into(), alpha_next_repo),
                ]),
            },
        ),
        (
            "beta".to_owned(),
            TeamPolicy {
                member_claim: "/teams/beta/members".into(),
                maintainer_claim: "/teams/beta/maintainers".into(),
                allowed_repositories: HashSet::from(["example/beta".into()]),
                local_repositories: HashMap::from([("example/beta".into(), beta_repo)]),
            },
        ),
    ]);
    let workspaces =
        Arc::new(TeamWorkspaces::new(root.join("workspaces"), policies.clone()).unwrap());
    workspaces
        .configure("alpha", "example/alpha", "main", None, "fixture")
        .unwrap();
    workspaces
        .configure("beta", "example/beta", "stable", None, "fixture")
        .unwrap();
    let sessions = Arc::new(InMemorySessions::new(3600));
    let durable = durable_workspaces.is_some();
    let mut engines = EngineRegistry::new();
    let mut catalogs = CatalogRegistry::new();
    let grants = Arc::new(InMemoryGrants::new());
    if durable {
        engines.register(Arc::new(WorkspaceQueryEngine(EngineInfo {
            id: EngineId::new("fixture"),
            kind: "fixture".into(),
            endpoint: "http://fixture.invalid".into(),
            routing_group: None,
        })));
        catalogs.register(Arc::new(WorkspaceCatalog(CatalogId::new("fixture"))));
        grants.grant("rpc-alice", "fixture");
    }
    let owners = Arc::new(InMemoryNotebookOwners::default());
    let llm = Arc::new(InMemoryLlm::new());
    let user_state = Arc::new(InMemoryUserState::new());
    let state = AppState {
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
            catalog_bindings: if durable {
                vec![CatalogBindingConfig {
                    catalog: "fixture".into(),
                    engine: "fixture".into(),
                    native_catalog: "fixture".into(),
                    policy: BindingPolicy::Unprotected,
                }]
            } else {
                vec![]
            },
            default_engine: durable.then(|| "fixture".into()),
            default_catalog: durable.then(|| "fixture".into()),
        },
        engines,
        catalogs,
        grants,
        audit: Arc::new(InMemoryAudit::new()),
        notebooks: Arc::new(legacy.clone()),
        notebook_owners: owners.clone(),
        notebook_write: Arc::new(tokio::sync::Mutex::new(())),
        team_workspaces: Some(workspaces.clone()),
        durable_workspaces,
        team_git_targets,
        llm: llm.clone(),
        shared_models: None,
        current_identity,
        access: None,
        shared_model_use_enabled: false,
        conversations: Arc::new(InMemoryConversations::default()),
        exchanges: Arc::new(InMemoryExchanges::default()),
        compiled_contracts: None,
        contracts: Arc::new(vec![]),
        http: reqwest::Client::new(),
        sessions: sessions.clone(),
        handshakes: Arc::new(InMemoryHandshakes::new(300)),
        session_ttl_seconds: 3600,
        user_state: user_state.clone(),
        secrets: Arc::new(InMemorySecrets::new()),
        identity: None,
        // The four model fixtures use an isolated HTTP mock; real identity still
        // comes from verified sessions and the current provider below.
        dev_login: model_identity.is_some(),
        metrics: Arc::new(Metrics::new()),
    };
    Fixture {
        temp,
        llm,
        user_state,
        app: app(Arc::new(state)),
        dir,
        root,
        policies,
        workspaces,
        sessions,
        _legacy: legacy,
        owners,
        model_identity,
    }
}

#[derive(Default)]
pub struct ModelIdentity(pub Mutex<HashMap<String, Vec<String>>>);

#[async_trait::async_trait]
impl CurrentIdentityProvider for ModelIdentity {
    async fn current(&self, user_uuid: &str) -> Result<CurrentIdentity> {
        let groups = self
            .0
            .lock()
            .unwrap()
            .get(user_uuid)
            .cloned()
            .ok_or_else(|| CoreError::Unauthorized("unknown fixture identity".into()))?;
        Ok(CurrentIdentity {
            user_uuid: user_uuid.into(),
            active: true,
            roles: vec![Role::Editor],
            groups,
        })
    }
    async fn group_exists(&self, _: &str) -> Result<bool> {
        Ok(false)
    }
}

pub async fn model_fixture() -> Fixture {
    let identity = Arc::new(ModelIdentity::default());
    fixture_with_model_services(Some(identity.clone()), None, Some(identity)).await
}

pub async fn verified_editor(fixture: &Fixture, subject: &str, groups: &[&str]) -> String {
    let id = match subject {
        "alice" => 1,
        "bob" => 2,
        "carol" => 3,
        "revoked" => 4,
        _ => panic!("unknown test subject {subject}"),
    };
    let user_uuid = format!("bbbbbbbb-bbbb-4bbb-8bbb-{id:012x}");
    let groups: Vec<String> = groups.iter().map(|group| (*group).into()).collect();
    if let Some(provider) = &fixture.model_identity {
        provider
            .0
            .lock()
            .unwrap()
            .insert(user_uuid.clone(), groups.clone());
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    fixture
        .sessions
        .create_verified(
            &Identity {
                subject: subject.into(),
                roles: vec![Role::Editor],
                groups,
                user_uuid: Some(user_uuid),
                display_name: None,
            },
            None,
            now,
        )
        .await
        .unwrap()
        .sid
}

pub fn git(dir: &Path, args: &[&str]) {
    let output = std::process::Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {:?}: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
}

pub fn git_output(dir: &Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {:?}: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

pub fn session_checkouts(root: &Path, team: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for subject in std::fs::read_dir(root.join("workspaces").join(team).join("sessions")).unwrap() {
        for session in std::fs::read_dir(subject.unwrap().path()).unwrap() {
            found.push(session.unwrap().path());
        }
    }
    found.sort();
    found
}

pub fn only_session_checkout(root: &Path, team: &str) -> PathBuf {
    let found = session_checkouts(root, team);
    assert_eq!(found.len(), 1);
    found[0].clone()
}

pub async fn notebook_sql(app: &Router, path: &str, sid: &str) -> String {
    let response = call(app, "GET", path, Some(sid), json!({}), &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let value: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap(),
    )
    .unwrap();
    value["cells"][0]["sql"].as_str().unwrap().to_owned()
}

pub fn bare_repository(root: &Path, team: &str, branch: &str, base_sql: &str) -> PathBuf {
    let bare = root.join(format!("{team}.git"));
    std::fs::create_dir_all(root).unwrap();
    git(root, &["init", "-q", "--bare", bare.to_str().unwrap()]);
    let seed = root.join(format!("{team}-seed"));
    git(root, &["init", "-q", seed.to_str().unwrap()]);
    git(&seed, &["config", "user.name", "fixture"]);
    git(&seed, &["config", "user.email", "fixture@example.invalid"]);
    std::fs::write(
        seed.join("base.aster"),
        format!("# aster notebook v2\n# title: Base\n-- cell c1\n{base_sql}\n"),
    )
    .unwrap();
    git(&seed, &["add", "base.aster"]);
    git(&seed, &["commit", "-qm", "base"]);
    git(&seed, &["branch", "-M", branch]);
    git(&seed, &["remote", "add", "origin", bare.to_str().unwrap()]);
    git(&seed, &["push", "-q", "origin", branch]);
    bare
}

pub struct CurrentGroups(pub Mutex<Vec<String>>);

#[async_trait::async_trait]
impl CurrentIdentityProvider for CurrentGroups {
    async fn current(&self, user_uuid: &str) -> Result<CurrentIdentity> {
        Ok(CurrentIdentity {
            user_uuid: user_uuid.into(),
            active: true,
            roles: vec![Role::Viewer],
            groups: self.0.lock().unwrap().clone(),
        })
    }

    async fn group_exists(&self, _: &str) -> Result<bool> {
        Ok(false)
    }
}

pub async fn call(
    app: &Router,
    method: &str,
    path: &str,
    sid: Option<&str>,
    body: serde_json::Value,
    extra: &[(&str, &str)],
) -> Response<Body> {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header("content-type", "application/json");
    if let Some(sid) = sid {
        request = request.header("cookie", format!("aster_session={sid}"));
    }
    for (name, value) in extra {
        request = request.header(*name, *value);
    }
    app.clone()
        .oneshot(request.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap()
}

pub fn notebook(sql: &str) -> serde_json::Value {
    json!({"id":"sales", "title":"Sales", "engine":null, "cells":[{"id":"c1", "sql":sql}]})
}

pub async fn json_body(response: Response<Body>) -> serde_json::Value {
    serde_json::from_slice(
        &axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap(),
    )
    .unwrap()
}

pub type Helper = (Arc<AtomicU64>, tokio::task::JoinHandle<std::io::Result<()>>);
pub async fn start_helper(f: &Fixture, alice: Option<&str>) -> Helper {
    let calls = Arc::new(AtomicU64::new(0));
    let seen = calls.clone();
    let mock = axum::Router::new().route(
        "/v1/chat/completions",
        axum::routing::post(move || {
            let seen = seen.clone();
            async move {
                seen.fetch_add(1, Ordering::SeqCst);
                axum::Json(json!({"choices":[{"message":{"content":"SELECT 1"}}]}))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move { axum::serve(listener, mock).await });
    if let Some(alice) = alice {
        assert_eq!(
            call(
                &f.app,
                "PUT",
                "/api/llm/go",
                Some(alice),
                json!({"base_url":format!("http://{addr}/v1"),"model":"go","api_key":"fake"}),
                &[],
            )
            .await
            .status(),
            StatusCode::OK
        );
    } else {
        // The team-only identity provider cannot register personal models.
        f.llm
            .put(LlmConfig {
                subject: "alice".into(),
                id: "go".into(),
                base_url: format!("http://{addr}/v1"),
                model: "go".into(),
                api_key: "fake".into(),
            })
            .await
            .unwrap();
    }
    (calls, task)
}
