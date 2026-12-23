//! Restart the router under each revision, retaining the same verified session
//! and private stores. Both targets remain available so denial must come from policy.
use super::{
    ai_context_boundary::{capture, state, Capture, SEND},
    backend_identity::{managed_call, CountingCatalog, CountingEngine},
    managed_compute::{verified_session, Membership},
    Contract,
};
use aster_core::{BindingPolicy, CatalogBindingConfig, CatalogId, InMemorySecrets};
use aster_server::AppState;
use axum::{http::StatusCode, Router};
use cucumber::{given, then, when};
use serde_json::json;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

pub(super) struct Replacement {
    stores: AppState,
    capture: Capture,
    calls: Arc<AtomicUsize>,
    sid: String,
    router: Router,
}

impl Replacement {
    async fn restart(&mut self, revision: &str) {
        let group = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
        let mut app = state(&self.capture).await;
        app.dev_login = false;
        app.sessions = self.stores.sessions.clone();
        app.user_state = self.stores.user_state.clone();
        app.conversations = self.stores.conversations.clone();
        app.current_identity = Some(Arc::new(Membership {
            groups: vec![group.into()],
            ..Default::default()
        }));
        app.engines
            .register(Arc::new(CountingEngine::new("west", self.calls.clone())));
        app.catalogs.register(Arc::new(CountingCatalog {
            id: CatalogId::new("sales"),
            calls: Default::default(),
        }));
        app.config.catalog_bindings.push(CatalogBindingConfig {
            catalog: "sales".into(),
            engine: "west".into(),
            native_catalog: "sales".into(),
            policy: BindingPolicy::Protected,
        });
        let secrets = InMemorySecrets::new();
        secrets.set("ASTER_AI_TOKEN_FINANCE", "fixture");
        app.secrets = Arc::new(secrets);
        let grants = match revision {
            "r7" => {
                json!({"profile":"user","catalogs":["sales"],"compute":[{"catalog":"sales","engine":"west"}],"ai":[{"model":"finance","action":"chat"}]})
            }
            "r8" => json!({"profile":"user","catalogs":[],"compute":[],"ai":[]}),
            _ => unreachable!(),
        };
        let policy = json!({
            "version":1,"revision":revision,"groups":{(group):grants},
            "models":{"finance":{"model":"fixture","base_url":self.capture.origin,"token_env":"ASTER_AI_TOKEN_FINANCE"}}
        });
        app.access = Some(Arc::new(serde_json::from_value(policy).unwrap()));
        self.router = aster_server::app(Arc::new(app));
    }

    async fn both(&self, engine: &str, helper: &str, revision: &str, expected: StatusCode) {
        let query = json!({"engine":engine,"catalog_context":"sales","sql":"SELECT 1"});
        let chat =
            json!({"notebook":"base","helper":helper,"prompt":"hello","expectedRevision":revision});
        for (path, body) in [("/api/query", query), (SEND, chat)] {
            let (status, result) = managed_call(&self.router, &self.sid, path, Some(body)).await;
            assert_eq!(status, expected, "{path}: {result}");
        }
    }

    fn assert_only_initial_requests(&self) {
        assert_eq!(self.calls.load(Ordering::SeqCst), 1);
        assert_eq!(self.capture.seen.lock().unwrap().len(), 1);
    }
}

#[given(r#"Alice used "west" and "finance" under policy "r7""#)]
async fn first_use(world: &mut Contract) {
    let capture = capture().await;
    let stores = state(&capture).await;
    let sid = verified_session(stores.sessions.as_ref(), "alice", vec![]).await;
    let mut f = Replacement {
        stores,
        capture,
        calls: Default::default(),
        sid,
        router: Router::new(),
    };
    f.restart("r7").await;
    let (status, _) = managed_call(
        &f.router,
        &f.sid,
        "/aster.v1.Aster/PutNotebookHelper",
        Some(json!({"notebook":"base","helper":"shared/finance"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    f.both("west", "shared/finance", "0", StatusCode::OK).await;
    f.assert_only_initial_requests();
    let (status, _) = managed_call(
        &f.router,
        &f.sid,
        "/api/state",
        Some(json!({"engine":"west"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    world.replacement = Some(f);
}

#[given(r#"active Terraform policy "r8" removed her grants for both"#)]
async fn replaced(world: &mut Contract) {
    world.replacement.as_mut().unwrap().restart("r8").await;
}

#[when("Alice retries both calls in her existing session with the saved identifiers")]
async fn retry(world: &mut Contract) {
    let f = world.replacement.as_ref().unwrap();
    let engine = f
        .stores
        .user_state
        .get("alice")
        .await
        .unwrap()
        .unwrap()
        .engine
        .unwrap();
    let helper = f
        .stores
        .user_state
        .get_helper("alice", "base")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(engine, "west");
    assert_eq!(helper, "shared/finance");
    f.both(&engine, &helper, "1", StatusCode::FORBIDDEN).await;
}

#[then("neither the engine nor the model receives a request")]
fn refused(world: &mut Contract) {
    world
        .replacement
        .as_ref()
        .unwrap()
        .assert_only_initial_requests();
}

#[then(r#"restarting Aster with "r8" keeps both requests denied"#)]
async fn restart(world: &mut Contract) {
    replaced(world).await;
    retry(world).await;
    refused(world);
}

#[given("Alice has a pending tool request in an authorized conversation")]
async fn pending(world: &mut Contract) {
    use aster_core::conversation::{NotebookToolCall, ToolTurn};
    first_use(world).await;
    let history = &world.replacement.as_ref().unwrap().stores.conversations;
    let mut conversation = history.get("alice", "base").await.unwrap();
    assert_eq!(conversation.messages[0].helper, "shared/finance");
    // Persist a confirmation left by a previous deployment. Managed startup
    // disables MCP registration, so no external tool server is required.
    conversation.pending = Some(ToolTurn {
        id: "pending".into(),
        user: conversation.messages[0].clone(),
        messages: vec![],
        tools: vec![],
        call: Some(NotebookToolCall {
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
    history
        .save_turn("alice", "base", 1, conversation)
        .await
        .unwrap();
}

#[when("Alice loses permission for the action and confirms the request")]
async fn confirm(world: &mut Contract) {
    replaced(world).await;
    let f = world.replacement.as_ref().unwrap();
    let pending = f.stores.conversations.get("alice", "base").await.unwrap();
    let (status, result) = managed_call(
        &f.router,
        &f.sid,
        SEND,
        Some(json!({
            "notebook":"base", "session":pending.id, "toolConfirmation":"nonce",
            "expectedRevision":pending.revision.to_string()
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{result}");
    assert!(
        result.to_string().contains("helper unavailable"),
        "{result}"
    );
}

#[then("neither the tool nor the model receives a new request")]
async fn unreserved(world: &mut Contract) {
    let f = world.replacement.as_ref().unwrap();
    f.assert_only_initial_requests();
    // resume() must reserve the turn in storage before dispatching any tool.
    let record = f.stores.conversations.get("alice", "base").await.unwrap();
    assert_eq!(record.revision, 2);
    let turn = record.pending.unwrap();
    assert_eq!(turn.phase, "confirmation");
    assert_eq!(turn.calls, 0);
}
