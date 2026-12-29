use super::{
    ai_context_boundary::{capture, state, Capture, SEND},
    backend_identity::managed_call,
    managed_compute::{verified_session, Membership},
    Contract,
};
use aster_core::InMemorySecrets;
use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
    Router,
};
use cucumber::{given, then, when};
use serde_json::json;
use std::{sync::Arc, time::Duration};
use tokio::process::Command;
use tower::ServiceExt;

const ADMIN: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const USER: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";

pub(super) struct Startup {
    dir: tempfile::TempDir,
    server: Command,
    helper: Option<Capture>,
}

impl Startup {
    fn new() -> Self {
        let mut fixture = Self::local();
        fixture.server.env(
            "ASTER_ACCESS_POLICY_FILE",
            fixture.dir.path().join("policy.json"),
        );
        fixture
    }

    fn local() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut server = Command::new(env!("CARGO_BIN_EXE_aster-server"));
        server
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", dir.path())
            .env("ASTER_NOTEBOOK_DIR", dir.path().join("notebooks"))
            .env("ASTER_BIND", "127.0.0.1:0")
            .env("ASTER_METRICS_BIND", "")
            .kill_on_drop(true);
        Self {
            dir,
            server,
            helper: None,
        }
    }

    // The separate process proves readiness. Drive the router with the same
    // policy bytes and synthetic verified identities, without a live IdP.
    async fn session(&self, group: &str) -> (Router, String) {
        let mut app = state(self.helper.as_ref().unwrap()).await;
        app.dev_login = false;
        let policy = std::fs::read(self.dir.path().join("policy.json")).unwrap();
        app.access = Some(Arc::new(serde_json::from_slice(&policy).unwrap()));
        app.current_identity = Some(Arc::new(Membership {
            groups: vec![group.into()],
            ..Default::default()
        }));
        let secrets = InMemorySecrets::new();
        secrets.set("ASTER_AI_TOKEN_SUMMARY", "fixture");
        app.secrets = Arc::new(secrets);
        assert!(app.shared_models.is_none() && app.team_git_targets.is_none());
        let sid = verified_session(app.sessions.as_ref(), "alice", vec![]).await;
        (aster_server::app(Arc::new(app)), sid)
    }
}

#[given("legacy grants exist and the required policy file is missing")]
fn missing_policy(world: &mut Contract) {
    let mut f = Startup::new();
    f.server.env("ASTER_GRANTS", "alice:trino-local").env(
        "ASTER_CATALOG_BINDINGS",
        "polaris;trino-local;polaris;unprotected",
    );
    world.startup = Some(f);
}

#[given(expr = "ASTER_ENGINES is {string}")]
fn engine_config(world: &mut Contract, engines: String) {
    let mut fixture = Startup::local();
    fixture.server.env("ASTER_ENGINES", engines);
    world.startup = Some(fixture);
}

#[then("startup fails naming the unknown engine kind")]
fn unknown_engine(world: &mut Contract) {
    assert!(
        world.body.contains("unknown engine kind: duckdb"),
        "{}",
        world.body
    );
}

#[when("Aster starts")]
async fn start(world: &mut Contract) {
    let server = &mut world.startup.as_mut().unwrap().server;
    let output = tokio::time::timeout(Duration::from_secs(10), server.output())
        .await
        .expect("Aster kept running with invalid configuration")
        .unwrap();
    assert!(!output.status.success());
    world.body = String::from_utf8(output.stderr).unwrap();
}

#[then("it does not become ready to serve protected requests")]
fn refused(world: &mut Contract) {
    assert!(
        world.body.contains("cannot read access policy"),
        "{}",
        world.body
    );
}

#[given(r#"OIDC and current group lookup are configured with valid Terraform policy "r8""#)]
async fn configured(world: &mut Contract) {
    let mut f = Startup::new();
    let helper = capture().await;
    let policy = json!({
        "version":1,"revision":"r8",
        "groups":{
            (ADMIN):{"profile":"admin","catalogs":[],"compute":[],"ai":[]},
            (USER):{"profile":"user","catalogs":[],"compute":[],"ai":[{"model":"summary","action":"chat"}]}
        },
        "models":{"summary":{"model":"fixture","base_url":helper.origin,"token_env":"ASTER_AI_TOKEN_SUMMARY"}}
    });
    std::fs::write(f.dir.path().join("policy.json"), policy.to_string()).unwrap();
    f.helper = Some(helper);
    f.server
        .env("ASTER_OIDC_ISSUER", "https://id.example.invalid/")
        .env("ASTER_IDP_USER_UUID_CLAIM", "uuid")
        .env("ASTER_AUTHENTIK_API_ORIGIN", "https://id.example.invalid/")
        .env("ASTER_AUTHENTIK_READ_TOKEN", "fixture")
        .env("ASTER_AI_TOKEN_SUMMARY", "fixture");
    world.startup = Some(f);
}

#[given("the legacy shared model registry and team Git are disabled")]
fn disabled(world: &mut Contract) {
    world
        .startup
        .as_mut()
        .unwrap()
        .server
        .env("ASTER_TEAM_GIT_ENABLED", "0")
        .env("ASTER_SHARED_MODELS_ENABLED", "0");
}

#[when("Aster starts with healthy runtime stores")]
async fn ready(world: &mut Contract) {
    let (mut child, _) = launch(&mut world.startup.as_mut().unwrap().server).await;
    child.kill().await.unwrap();
}

async fn launch(server: &mut Command) -> (tokio::process::Child, std::net::SocketAddr) {
    let addr = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let mut child = server.env("ASTER_BIND", addr.to_string()).spawn().unwrap();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            assert!(child.try_wait().unwrap().is_none(), "startup failed");
            if let Ok(response) = client.get(format!("http://{addr}/readyz")).send().await {
                assert_eq!(response.status(), StatusCode::OK);
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("readiness timeout");
    (child, addr)
}

async fn request_notebooks(world: &mut Contract, oidc: bool) {
    let mut fixture = Startup::local();
    if oidc {
        fixture
            .server
            .env("ASTER_OIDC_ISSUER", "https://id.example.invalid/");
    }
    let (mut child, addr) = launch(&mut fixture.server).await;
    let response = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap()
        .get(format!("http://{addr}/api/notebooks"))
        .header("x-aster-subject", "alice")
        .send()
        .await
        .unwrap();
    world.status = Some(response.status());
    world.json = Some(response.json().await.unwrap());
    child.kill().await.unwrap();
}

#[given("a local server without an issuer accepts the development header for Alice")]
async fn development_header(world: &mut Contract) {
    request_notebooks(world, false).await;
    assert_eq!(world.status, Some(StatusCode::OK));
    assert!(world.json.as_ref().unwrap().is_array());
}

#[when(r#"the same request to "/api/notebooks" sends "x-aster-subject: alice" with ASTER_OIDC_ISSUER set"#)]
async fn configured_issuer(world: &mut Contract) {
    request_notebooks(world, true).await;
}

#[then("the server requires sign-in")]
fn sign_in_required(world: &mut Contract) {
    assert_eq!(world.json.as_ref().unwrap()["error"], "sign in required");
}

#[then(r#"an Admin can inspect "r8""#)]
async fn inspect(world: &mut Contract) {
    let (app, sid) = world.startup.as_ref().unwrap().session(ADMIN).await;
    let request = Request::get("/admin")
        .header("cookie", format!("aster_session={sid}"))
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let html = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    assert!(std::str::from_utf8(&html)
        .unwrap()
        .contains("Active revision <code>r8</code>"));
}

#[then("a User with an approved shared chat grant can chat without a database registration")]
async fn registered_by_policy(world: &mut Contract) {
    let f = world.startup.as_ref().unwrap();
    let (app, sid) = f.session(USER).await;
    let body = json!({"notebook":"base","helper":"shared/summary","prompt":"hello","expectedRevision":"0"});
    let (status, result) = managed_call(&app, &sid, SEND, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(f.helper.as_ref().unwrap().seen.lock().unwrap().len(), 1);
}

#[when("an Admin and a User each try to register an MCP connection")]
async fn managed_registration(world: &mut Contract) {
    let f = world.startup.as_ref().unwrap();
    for group in [ADMIN, USER] {
        let (app, sid) = f.session(group).await;
        let body = json!({"id":"analytics","name":"Analytics","url":"https://tools.example.invalid/mcp","auth":"none","enabled":true});
        let (status, result) =
            managed_call(&app, &sid, "/aster.v1.Aster/PutMcpConnection", Some(body)).await;
        assert!(status == StatusCode::FORBIDDEN, "{status}: {result}");
        let (status, list) = managed_call(
            &app,
            &sid,
            "/aster.v1.Aster/ListMcpConnections",
            Some(json!({})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{list}");
        world.mcp_lists.push(list);
    }
}

#[then("both requests are refused and neither profile sees connections or management rights")]
fn no_registry(world: &mut Contract) {
    assert_eq!(world.mcp_lists.len(), 2);
    for list in &world.mcp_lists {
        assert!(list.is_object(), "{list}");
        assert_ne!(list["configured"], true, "{list}");
        assert_ne!(list["canManage"], true, "{list}");
        assert!(
            list["connections"].as_array().is_none_or(Vec::is_empty),
            "{list}"
        );
    }
}

#[then("both AI settings pages signal managed access to the browser")]
async fn managed_pages(world: &mut Contract) {
    let fixture = world.startup.as_ref().unwrap();
    for group in [ADMIN, USER] {
        let (app, sid) = fixture.session(group).await;
        let request = Request::get("/settings/llm")
            .header("cookie", format!("aster_session={sid}"))
            .body(Body::empty())
            .unwrap();
        let response = app.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        let html = std::str::from_utf8(&bytes).unwrap();
        assert!(html.contains(r#"<body data-managed="true">"#));
        assert!(html.contains(r#"id="ai-registry""#));
    }
}
