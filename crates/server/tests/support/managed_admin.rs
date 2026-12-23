//! Inspect the same policy and exercise the same session before and after an
//! identity change. The route, session lookup and grant checks are Aster's.
use super::{
    ai_context_boundary::{capture, Capture, SEND},
    backend_identity::{managed_call, CountingEngine},
    odcs_ai_context::TestDatabase,
    save_notebook_via_api, Contract,
};
use aster_core::{
    BindingPolicy, CurrentIdentity, CurrentIdentityProvider, EngineId, Grants, Identity,
    InMemorySecrets, Result, Role,
};
use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
    Router,
};
use cucumber::{given, then, when};
use serde_json::{json, Value};
use std::{
    sync::{atomic::Ordering, Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};
use tower::ServiceExt;

// PgStore is private to the server. Reuse the actual migration and grant
// implementation here without exposing additional runtime API.
#[allow(dead_code, unused_imports)]
#[path = "../../src/store.rs"]
mod store;

// Policy group keys are immutable provider IDs. "analysts" is the human alias.
const ANALYSTS: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const INSPECTORS: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const FINANCE: &str = "dddddddd-dddd-4ddd-8ddd-dddddddddddd";
const TOKEN_ENV: &str = "ASTER_AI_TOKEN_ADMIN_FIXTURE";
const TOKEN: &str = "disposable-admin-fixture-token";

#[derive(Default)]
struct Membership(Mutex<Vec<String>>);

#[async_trait::async_trait]
impl CurrentIdentityProvider for Membership {
    async fn current(&self, user_uuid: &str) -> Result<CurrentIdentity> {
        Ok(CurrentIdentity {
            user_uuid: user_uuid.into(),
            active: true,
            roles: vec![Role::Editor],
            groups: self.0.lock().unwrap().clone(),
        })
    }

    async fn group_exists(&self, id: &str) -> Result<bool> {
        Ok(matches!(id, ANALYSTS | INSPECTORS | FINANCE))
    }
}

#[derive(Default)]
pub(super) struct Fixture {
    router: Option<Router>,
    sid: String,
    membership: Arc<Membership>,
    html: String,
    helper: Option<Capture>,
    legacy: Option<(Arc<store::PgStore>, TestDatabase)>,
    resources: Vec<Value>,
}

async fn start(world: &mut Contract, subject: &str, group: &str, analyst_profile: &str) {
    world.engine = Some("east".into());
    world.catalog = Some("sales".into());
    world.extra_engine = Some("west".into());
    world.extra_bound_catalog = Some("payroll".into());
    let mut state = world.state();
    let app = Arc::get_mut(&mut state).unwrap();
    let fixture = &mut world.managed_admin;
    if let Some((grants, _)) = &fixture.legacy {
        app.grants = grants.clone();
    }
    let origin = if let Some(helper) = &fixture.helper {
        app.http = helper.http.clone();
        helper.origin.as_str()
    } else {
        "https://summary.example.invalid"
    };
    let secrets = Arc::new(InMemorySecrets::new());
    secrets.set(TOKEN_ENV, TOKEN);
    app.secrets = secrets;
    app.access = Some(Arc::new(serde_json::from_value(json!({
        "version": 1, "revision": "r7",
        "models": {
            "summary":{"model":"internal-summary","base_url":origin,"token_env":TOKEN_ENV},
            "finance":{"model":"internal-finance","base_url":origin,"token_env":TOKEN_ENV}
        },
        "groups": {
            (ANALYSTS): {
                "profile":analyst_profile, "catalogs":["sales"],
                "compute":[{"catalog":"sales","engine":"east"}],
                "ai":[{"model":"summary","action":"chat"}]
            },
            (FINANCE): {
                "profile":"user", "catalogs":["payroll","sales"],
                "compute":[{"catalog":"payroll","engine":"west"},{"catalog":"sales","engine":"west"}],
                "ai":[{"model":"finance","action":"chat"}]
            },
            (INSPECTORS): {"profile":"admin","catalogs":[],"compute":[],"ai":[]}
        }
    })).unwrap()));
    // Both engines can serve both catalogs. Exclusion must come from grants.
    let mut bindings = Vec::new();
    for engine in ["east", "west"] {
        app.engines
            .register(Arc::new(CountingEngine::new(engine, world.calls.clone())));
        for binding in &app.config.catalog_bindings {
            let mut pair = binding.clone();
            pair.policy = BindingPolicy::Protected;
            pair.engine = engine.into();
            pair.native_catalog = pair.catalog.clone();
            bindings.push(pair);
        }
    }
    app.config.catalog_bindings = bindings;
    app.dev_login = false;
    *fixture.membership.0.lock().unwrap() = vec![group.into()];
    app.current_identity = Some(fixture.membership.clone());
    fixture.sid = app
        .sessions
        .create_verified(
            &Identity {
                subject: subject.into(),
                roles: vec![Role::Editor],
                groups: vec![group.into()],
                user_uuid: Some("cccccccc-cccc-4ccc-8ccc-cccccccccccc".into()),
                display_name: None,
            },
            None,
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs() as i64,
        )
        .await
        .unwrap()
        .sid;
    fixture.router = Some(aster_server::app(state));
}

impl Fixture {
    fn router(&self) -> &Router {
        self.router.as_ref().unwrap()
    }

    async fn page(&mut self, path: &str) -> StatusCode {
        let response = self
            .router()
            .clone()
            .oneshot(
                Request::get(path)
                    .header("cookie", format!("aster_session={}", self.sid))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        self.html = String::from_utf8(
            to_bytes(response.into_body(), 2 << 20)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        status
    }

    async fn get(&self, path: &str) -> Value {
        let (status, value) = managed_call(self.router(), &self.sid, path, None).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        value
    }

    async fn query(&self) -> StatusCode {
        managed_call(
            self.router(),
            &self.sid,
            "/api/query",
            Some(json!({"catalog_context":"sales","engine":"east","sql":"SELECT 1"})),
        )
        .await
        .0
    }

    async fn chat(&self, model: &str) -> StatusCode {
        managed_call(self.router(), &self.sid, SEND, Some(json!({
            "notebook":"base", "helper":format!("shared/{model}"), "prompt":"Explain sales", "expectedRevision":"0"
        }))).await.0
    }
}

#[given(r#"Terraform policy "r7" for group "analysts" is active"#)]
#[given(r#"Alice's only group grants Admin and access to "east""#)]
async fn analysts(world: &mut Contract) {
    start(world, "alice", ANALYSTS, "admin").await;
}

#[when("an Admin opens the Admin tab")]
#[when("Ada opens the Admin tab")]
async fn inspect(world: &mut Contract) {
    assert_eq!(world.managed_admin.page("/admin").await, StatusCode::OK);
}

#[then(r#"the tab shows revision "r7" and the group's catalog, compute and AI rules"#)]
#[then("Ada can inspect the active policy")]
fn active(world: &mut Contract) {
    let html = &world.managed_admin.html;
    assert!(html.contains("Active revision <code>r7</code>"));
    let row = html
        .split("</tr>")
        .find(|row| row.contains(ANALYSTS))
        .unwrap();
    for rule in ["admin", "sales", "sales / east", "summary / chat"] {
        assert!(row.contains(&format!("<td>{rule}</td>")), "missing {rule}");
    }
}

#[then("it offers no edit controls and displays no credentials")]
fn read_only(world: &mut Contract) {
    let html = &world.managed_admin.html;
    let main = html
        .split_once("<main")
        .unwrap()
        .1
        .split_once("</main>")
        .unwrap()
        .0
        .to_ascii_lowercase();
    for control in [
        "<form",
        "<input",
        "<button",
        "<textarea",
        "<select",
        "contenteditable",
    ] {
        assert!(!main.contains(control), "unexpected {control}");
    }
    for private in [
        TOKEN,
        TOKEN_ENV,
        "summary.example.invalid",
        "internal-summary",
    ] {
        assert!(
            !html.contains(private),
            "private model configuration exposed"
        );
    }
}

#[then("an attempt to change shared model grants through Aster is refused")]
async fn immutable(world: &mut Contract) {
    let fixture = &world.managed_admin;
    let response = fixture
        .router()
        .clone()
        .oneshot(
            Request::put("/api/admin/shared-models/summary/grants")
                .header("cookie", format!("aster_session={}", fixture.sid))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"expected_revision":1,"grants":[]}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert!(
        matches!(
            response.status(),
            StatusCode::FORBIDDEN | StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED
        ),
        "unexpected grant response: {}",
        response.status()
    );
}

#[given("Alice has an open session")]
async fn open(world: &mut Contract) {
    let fixture = &mut world.managed_admin;
    assert_eq!(fixture.page("/admin").await, StatusCode::OK);
    assert_eq!(fixture.query().await, StatusCode::OK);
    assert_eq!(world.calls.load(Ordering::SeqCst), 1);
}

#[when("the identity provider removes Alice from that group without a policy change")]
fn remove(world: &mut Contract) {
    world.managed_admin.membership.0.lock().unwrap().clear();
}

#[then("her next request for Admin configuration is denied")]
async fn no_admin(world: &mut Contract) {
    assert_eq!(
        world.managed_admin.page("/admin").await,
        StatusCode::FORBIDDEN
    );
}

#[then(r#"her next query on "east" is refused before execution"#)]
async fn no_query(world: &mut Contract) {
    assert_eq!(world.managed_admin.query().await, StatusCode::FORBIDDEN);
    assert_eq!(
        world.calls.load(Ordering::SeqCst),
        1,
        "only the pre-removal query should run"
    );
}

async fn prepare_notebook(world: &mut Contract, owner: &str) {
    save_notebook_via_api(
        world,
        Some(owner),
        "editor",
        "base",
        "SELECT * FROM sales.orders",
    )
    .await;
    assert!(world.status.unwrap().is_success());
    world.managed_admin.helper = Some(capture().await);
}

#[given("Ada belongs only to the group that grants Admin")]
async fn inspector(world: &mut Contract) {
    prepare_notebook(world, "ada").await;
    start(world, "ada", INSPECTORS, "admin").await;
}

#[then(r#"a query on "east" and a chat with "summary" are both denied before dispatch"#)]
async fn no_dispatch(world: &mut Contract) {
    let fixture = &world.managed_admin;
    let helper = fixture.helper.as_ref().unwrap();
    assert_eq!(fixture.query().await, StatusCode::FORBIDDEN);
    assert_eq!(fixture.chat("summary").await, StatusCode::FORBIDDEN);
    assert_eq!(world.calls.load(Ordering::SeqCst), 0);
    assert!(helper.seen.lock().unwrap().is_empty());

    // Positive control on the very same session, notebook and endpoints.
    fixture.membership.0.lock().unwrap().push(ANALYSTS.into());
    assert_eq!(fixture.query().await, StatusCode::OK);
    assert_eq!(fixture.chat("summary").await, StatusCode::OK);
    assert_eq!(world.calls.load(Ordering::SeqCst), 1);
    assert_eq!(helper.seen.lock().unwrap().len(), 1);
}

#[given(r#"Alice signs in as a User in group "analysts""#)]
async fn user(world: &mut Contract) {
    prepare_notebook(world, "alice").await;
    start(world, "alice", ANALYSTS, "user").await;
}

const PICKERS: [(&str, &str, &str); 3] = [
    ("/api/catalogs", "id", "sales"),
    ("/api/engines?catalog_context=sales", "id", "east"),
    ("/api/llm?action=chat", "ref", "shared/summary"),
];

#[given(r#"analysts can use catalog "sales" on "east" and AI model "summary""#)]
async fn offered(world: &mut Contract) {
    for (path, key, expected) in PICKERS {
        let choices = world.managed_admin.get(path).await;
        assert!(
            choices
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry[key] == expected),
            "{path}"
        );
    }
}

#[given(r#"Alice has no access to "payroll", "west" or model "finance""#)]
async fn denied(world: &mut Contract) {
    let f = &world.managed_admin;
    let (metadata, _) =
        managed_call(f.router(), &f.sid, "/api/catalogs/payroll/namespaces", None).await;
    assert_eq!(metadata, StatusCode::FORBIDDEN);
    let (query, _) = managed_call(
        f.router(),
        &f.sid,
        "/api/query",
        Some(json!({"catalog_context":"sales","engine":"west","sql":"SELECT 1"})),
    )
    .await;
    assert_eq!(query, StatusCode::FORBIDDEN);
    assert_eq!(f.chat("finance").await, StatusCode::FORBIDDEN);
    assert_eq!(world.calls.load(Ordering::SeqCst), 0);
    assert!(f.helper.as_ref().unwrap().seen.lock().unwrap().is_empty());
}

#[when("Alice opens a notebook")]
async fn notebook(world: &mut Contract) {
    let f = &mut world.managed_admin;
    assert_eq!(f.page("/notebooks/base").await, StatusCode::OK);
    for marker in [
        r#"data-managed="true""#,
        r#"id="notebook-data""#,
        r#"id="notebook-engine""#,
        r#"id="helper""#,
    ] {
        assert!(f.html.contains(marker), "missing {marker}");
    }
}

#[then(r#"Alice can query authorized sales rows on "east" and request approved assistance from "summary""#)]
async fn permitted(world: &mut Contract) {
    let f = &world.managed_admin;
    let (status, result) = managed_call(f.router(), &f.sid, "/api/query",
        Some(json!({"catalog_context":"sales","engine":"east","sql":"SELECT * FROM sales.orders","notebook":"base","cell":"c1"}))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(result["rows"], json!([["alice"]]));
    assert_eq!(world.calls.load(Ordering::SeqCst), 1);
    assert_eq!(f.chat("summary").await, StatusCode::OK);
    let seen = f.helper.as_ref().unwrap().seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0]["model"], "internal-summary");
}

// These are the choices delivered to app.js. The browser suite separately
// exercises rendering and stale choices against its own transport fixture.
#[then(r#"the pickers omit "payroll", "west" and "finance""#)]
async fn filtered(world: &mut Contract) {
    let f = &world.managed_admin;
    for (path, key, expected) in PICKERS {
        let choices = f.get(path).await;
        assert_eq!(choices.as_array().unwrap().len(), 1, "{path}");
        assert_eq!(choices[0][key], expected);
    }
    let choice = f.get("/api/notebooks/base/helper").await;
    assert!(!choice.to_string().contains("finance"));
}

#[then("no Admin tab appears and a direct policy request is denied")]
async fn private(world: &mut Contract) {
    let f = &mut world.managed_admin;
    for hidden in [
        r#"href="/admin""#,
        ANALYSTS,
        INSPECTORS,
        FINANCE,
        TOKEN_ENV,
        TOKEN,
        "Group permissions",
    ] {
        assert!(!f.html.contains(hidden), "unexpected policy information");
    }
    assert_eq!(f.page("/admin").await, StatusCode::FORBIDDEN);
}

#[given(r#"a legacy database grant for "west" and no database shared model registration"#)]
async fn legacy_grant(world: &mut Contract) {
    let database = tokio::task::spawn_blocking(TestDatabase::isolated)
        .await
        .unwrap();
    let store = Arc::new(store::PgStore::connect(&database.url).await.unwrap());
    store.seed_grant("alice", "west").await.unwrap();
    assert!(store
        .allowed("alice", &EngineId::new("west"))
        .await
        .unwrap());
    assert!(!store
        .allowed("alice", &EngineId::new("east"))
        .await
        .unwrap());
    sqlx::raw_sql(include_str!(
        "../../../../migrations/0007_shared_models.sql"
    ))
    .execute(&store.pool)
    .await
    .unwrap();
    let registrations: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM shared_models")
        .fetch_one(&store.pool)
        .await
        .unwrap();
    assert_eq!(registrations, 0);
    world.managed_admin.legacy = Some((store, database));
}

#[given(r#"active policy permits only "east" for "sales" and model "summary" for Alice"#)]
async fn active_policy(world: &mut Contract) {
    start(world, "alice", ANALYSTS, "user").await;
    assert_eq!(world.managed_admin.query().await, StatusCode::OK);
    assert_eq!(world.calls.load(Ordering::SeqCst), 1);
}

#[when("Alice requests catalog details and lists resources through HTTP and RPC")]
async fn list_resources(world: &mut Contract) {
    let f = &mut world.managed_admin;
    let details = f.get("/api/catalog/detail?catalog=sales").await;
    let engines = f.get("/api/engines?catalog_context=sales").await;
    let catalogs = f.get("/api/catalogs").await;
    let models = f.get("/api/llm").await;
    let (status, rpc_engines) = managed_call(
        f.router(),
        &f.sid,
        "/aster.v1.Aster/ListEngines",
        Some(json!({"catalogContext":"sales"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, rpc_catalogs) = managed_call(
        f.router(),
        &f.sid,
        "/aster.v1.Aster/ListCatalogs",
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    for entries in [
        &details["permissions"]["engines"],
        &engines,
        &rpc_engines["engines"],
    ] {
        assert_eq!(entries.as_array().unwrap().len(), 1);
        assert_eq!(entries[0]["id"], "east");
        assert!(entries[0]["health"].is_string());
    }
    for entries in [&catalogs, &rpc_catalogs["catalogs"]] {
        assert_eq!(entries.as_array().unwrap().len(), 1);
        assert_eq!(entries[0]["id"], "sales");
    }
    assert_eq!(models.as_array().unwrap().len(), 1);
    assert_eq!(models[0]["ref"], "shared/summary");
    f.resources = vec![
        details,
        engines,
        catalogs,
        models,
        rpc_engines,
        rpc_catalogs,
    ];
}

#[then(r#""summary" is available and "west" and its health are absent"#)]
fn only_policy_resources(world: &mut Contract) {
    let resources = &world.managed_admin.resources;
    assert!(resources
        .iter()
        .any(|value| value[0]["ref"] == "shared/summary"));
    assert!(resources
        .iter()
        .all(|value| !value.to_string().contains("west")));
}

#[then("no engine endpoint or group rules appear in User responses")]
fn private_resources(world: &mut Contract) {
    for value in &world.managed_admin.resources {
        let data = value.to_string();
        for hidden in [
            "local",
            "engine.invalid",
            ANALYSTS,
            INSPECTORS,
            FINANCE,
            "\"groups\"",
            "\"profile\"",
        ] {
            assert!(
                !data.contains(hidden),
                "unexpected endpoint or group policy"
            );
        }
    }
}

#[then(r#"a direct query against "west" is denied"#)]
async fn west_denied(world: &mut Contract) {
    let f = &world.managed_admin;
    for path in ["/api/query", "/aster.v1.Aster/RunQuery"] {
        let (status, _) = managed_call(
            f.router(),
            &f.sid,
            path,
            Some(json!({
                "catalog":"sales","engine":"west","sql":"SELECT 1"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}");
    }
    assert_eq!(
        world.calls.load(Ordering::SeqCst),
        1,
        "only east should execute"
    );
}
