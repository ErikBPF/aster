//! A private helper must match both the authorized action and destination.
use super::{
    ai_context_boundary::{capture, state, Capture, SEND},
    backend_identity::{fixture_with_sessions, managed_call},
    managed_compute::{verified_session, Membership},
    Contract,
};
use axum::{http::StatusCode, Router};
use cucumber::{given, then, when};
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

pub(super) struct Helper {
    router: Router,
    sid: String,
    capture: Capture,
    executions: Arc<AtomicUsize>,
}

impl Helper {
    async fn call(&self, path: &str, body: Value) -> StatusCode {
        managed_call(&self.router, &self.sid, path, Some(body))
            .await
            .0
    }

    fn requests(&self) -> usize {
        self.capture.seen.lock().unwrap().len()
    }
}

#[given("Alice can only chat with \"summary\" at its approved destination")]
async fn chat_only(world: &mut Contract) {
    let capture = capture().await;
    let ai = state(&capture).await;
    let mut other = ai.llm.get("alice", "go").await.unwrap().unwrap();
    other.id = "wrong".into();
    other.base_url.push_str("/other");
    ai.llm.put(other).await.unwrap();
    let group = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    let (router, executions, _, sessions, _) = fixture_with_sessions("protected", |state| {
        state.dev_login = false;
        state.current_identity = Some(Arc::new(Membership {
            groups: vec![group.into()],
            ..Default::default()
        }));
        state.access = Some(Arc::new(serde_json::from_value(json!({
            "version":1,"revision":"r7",
            "groups":{(group):{"profile":"user","catalogs":[],"compute":[],"ai":[{"model":"summary","action":"chat"}]}},
            "models":{"summary":{"model":"fixture","base_url":capture.origin,"token_env":"ASTER_AI_TOKEN_SUMMARY"}}
        })).unwrap()));
        state.notebooks = ai.notebooks;
        state.notebook_owners = ai.notebook_owners;
        state.llm = ai.llm;
        state.http = ai.http;
    });
    let sid = verified_session(sessions.as_ref(), "alice", vec![]).await;
    world.managed_helper = Some(Helper {
        router,
        sid,
        capture,
        executions,
    });
}

#[given("Alice has a private helper for that model at that destination")]
async fn available(world: &mut Contract) {
    let f = world.managed_helper.as_ref().unwrap();
    let (status, models) = managed_call(&f.router, &f.sid, "/api/llm?action=chat", None).await;
    assert_eq!(status, StatusCode::OK);
    let models = models.as_array().unwrap();
    assert!(models.iter().any(|m| m["ref"] == "personal/go"));
    assert!(!models.iter().any(|m| m["ref"] == "personal/wrong"));
}

#[when("Alice chats using that helper")]
async fn chat(world: &mut Contract) {
    let f = world.managed_helper.as_ref().unwrap();
    let body =
        json!({"notebook":"base","helper":"personal/go","prompt":"hello","expectedRevision":"0"});
    world.status = Some(f.call(SEND, body).await);
}

#[then("the approved destination receives one chat request")]
fn received(world: &mut Contract) {
    assert_eq!(world.status, Some(StatusCode::OK));
    let f = world.managed_helper.as_ref().unwrap();
    let seen = f.capture.seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0]["model"], "fixture");
}

#[then("generating SQL with that helper is denied before dispatch")]
async fn no_generation(world: &mut Contract) {
    let f = world.managed_helper.as_ref().unwrap();
    let body = json!({"helper":"personal/go","prompt":"hello"});
    assert_eq!(f.call("/api/ai", body).await, StatusCode::FORBIDDEN);
    assert_eq!(f.requests(), 1);
}

#[then("a private helper pointing at a different destination cannot send the chat")]
async fn no_other_destination(world: &mut Contract) {
    let f = world.managed_helper.as_ref().unwrap();
    let body = json!({"notebook":"base","helper":"personal/wrong","prompt":"hello","expectedRevision":"1"});
    assert_eq!(f.call(SEND, body).await, StatusCode::FORBIDDEN);
    assert_eq!(f.requests(), 1);
}

#[then("Alice cannot run SQL without an explicit compute grant")]
async fn no_compute(world: &mut Contract) {
    let f = world.managed_helper.as_ref().unwrap();
    let body = json!({"engine":"shared","catalog_context":"lake","sql":"SELECT 1"});
    assert_eq!(f.call("/api/query", body).await, StatusCode::FORBIDDEN);
    assert_eq!(f.executions.load(Ordering::SeqCst), 0);
}
