//! Run each callback against an isolated in-process router and fake identity provider.
use aster_core::InMemoryLlm;
use aster_server::app;
use axum::{
    body::Body,
    http::{HeaderMap, Request, StatusCode},
    response::Response,
    Router,
};
use cucumber::{given, then, when};
use std::sync::{atomic::Ordering, Arc};
use tower::ServiceExt;

use super::Contract;
#[path = "oidc.rs"]
mod oidc;
use oidc::*;

pub(super) fn provider() -> Arc<dyn aster_core::IdentityProvider> {
    Arc::new(TrustedIdentity::default())
}

#[derive(Default)]
pub(super) struct Browser {
    pending: Vec<Login>,
    callbacks: Vec<HeaderMap>,
    transports: Vec<Transport>,
}

struct Login {
    app: Router,
    identity: Arc<TrustedIdentity>,
    store: Arc<ObservedHandshakes>,
    state: String,
    cookie: String,
}

impl Login {
    async fn begin(ttl: i64) -> Self {
        let (app, identity, store) = oidc_app(ttl);
        let (state, headers) = start_oidc(&app).await;
        Self {
            app,
            identity,
            store,
            state,
            cookie: binding(&headers),
        }
    }

    async fn redeem(&self, query: &str) -> Response {
        oidc_callback(&self.app, &self.state, Some(&self.cookie), query).await
    }

    fn exchanges(&self) -> usize {
        self.identity.exchanges.load(Ordering::SeqCst)
    }

    async fn assert_replay_denied(&self) {
        let exchanges = self.exchanges();
        let replay = self.redeem("code=valid").await;
        assert_eq!(replay.status(), StatusCode::FORBIDDEN);
        binding_cleared(replay.headers());
        assert!(!replay
            .headers()
            .get_all("set-cookie")
            .iter()
            .any(|v| v.as_bytes().starts_with(b"aster_session=")));
        assert_eq!(self.exchanges(), exchanges);
    }
}

#[given("an initiating browser has a short-lived HttpOnly SameSite Lax binding cookie")]
async fn initiating(world: &mut Contract) {
    world.oidc.pending.push(Login::begin(300).await);
}

#[when("a callback arrives without that binding or with another browser's binding")]
async fn foreign(world: &mut Contract) {
    let login = &world.oidc.pending[0];
    for cookie in [None, Some("__Host-aster_oidc_state=another-browser")] {
        let denied = oidc_callback(&login.app, &login.state, cookie, "code=valid").await;
        assert_eq!(denied.status(), StatusCode::FORBIDDEN);
        assert!(!denied.headers().contains_key("set-cookie"));
    }
}

#[then("no handshake is consumed and no provider exchange occurs")]
fn untouched(world: &mut Contract) {
    let login = &world.oidc.pending[0];
    assert_eq!(login.store.takes.load(Ordering::SeqCst), 0);
    assert_eq!(login.exchanges(), 0);
}

#[then("the initiating browser can still complete the original login exactly once")]
async fn original(world: &mut Contract) {
    let login = &world.oidc.pending[0];
    let accepted = login.redeem("code=valid").await;
    assert_eq!(accepted.status(), StatusCode::SEE_OTHER);
    binding_cleared(accepted.headers());
    assert_eq!(login.exchanges(), 1);
    login.assert_replay_denied().await;
}

// Store TTL, provider response, expected HTTP status and provider exchanges.
const MATCHING: [(i64, &str, StatusCode, usize); 4] = [
    (0, "code=valid", StatusCode::FORBIDDEN, 0),
    (300, "code=bad", StatusCode::FORBIDDEN, 1),
    (300, "error=access_denied", StatusCode::FORBIDDEN, 0),
    (300, "code=valid", StatusCode::SEE_OTHER, 1),
];

#[given("a callback matches the initiating browser binding")]
async fn matching(world: &mut Contract) {
    for (ttl, ..) in MATCHING {
        world.oidc.pending.push(Login::begin(ttl).await);
    }
}

#[when("the handshake expires or the provider refuses or completes the exchange")]
async fn exchange(world: &mut Contract) {
    assert_eq!(world.oidc.pending.len(), MATCHING.len());
    for (login, (_, suffix, status, exchanges)) in world.oidc.pending.iter().zip(MATCHING) {
        let response = login.redeem(suffix).await;
        assert_eq!(response.status(), status);
        assert_eq!(login.exchanges(), exchanges);
        assert_eq!(login.store.takes.load(Ordering::SeqCst), 1);
        world.oidc.callbacks.push(response.into_parts().0.headers);
    }
}

#[then("the binding cookie is cleared with matching scope and security attributes")]
fn cleared(world: &mut Contract) {
    assert_eq!(world.oidc.callbacks.len(), MATCHING.len());
    for headers in &world.oidc.callbacks {
        binding_cleared(headers);
    }
}

#[then("replay cannot mint a session")]
async fn replay(world: &mut Contract) {
    for login in &world.oidc.pending {
        login.assert_replay_denied().await;
    }
}

struct Transport {
    app: Router,
    secure: bool,
    name: &'static str,
    cookie: String,
}

#[given("the trusted callback URI is configured for HTTPS or an explicit HTTP demo")]
fn configured(world: &mut Contract) {
    for (uri, name, secure) in [
        ("http://localhost:8080/callback", "aster_oidc_state", false),
        (
            "https://aster.example.invalid/callback",
            "__Host-aster_oidc_state",
            true,
        ),
    ] {
        let mut state = test_state_with_llm(Arc::new(InMemoryLlm::new()));
        state.identity = Some(Arc::new(TrustedIdentity {
            callback_uri: Some(uri),
            ..Default::default()
        }));
        world.oidc.transports.push(Transport {
            app: app(Arc::new(state)),
            secure,
            name,
            cookie: String::new(),
        });
    }
}

#[when("a request spoofs the opposite Forwarded or X-Forwarded-Proto scheme")]
async fn spoofed(world: &mut Contract) {
    for case in &mut world.oidc.transports {
        let forwarded = if case.secure { "http" } else { "https" };
        let login = case
            .app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/login")
                    .header("x-forwarded-proto", forwarded)
                    .header("forwarded", format!("proto={forwarded}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(login.status(), StatusCode::SEE_OTHER);
        case.cookie = login.headers()["set-cookie"].to_str().unwrap().to_owned();
    }
}

#[then("cookie security follows the trusted callback configuration")]
async fn security(world: &mut Contract) {
    for case in &world.oidc.transports {
        let set = &case.cookie;
        let name = case.name;
        assert!(set.starts_with(&format!("{name}=")));
        assert_eq!(set.contains("; Secure"), case.secure);
        assert!(set.contains("Path=/; HttpOnly; SameSite=Lax"));
        assert!(set.ends_with("Max-Age=300"));
        let cookie = set.split(';').next().unwrap();
        let returned = cookie.split_once('=').unwrap().1;
        let complete = oidc_callback(&case.app, returned, Some(cookie), "code=valid").await;
        assert_eq!(complete.status(), StatusCode::SEE_OTHER);
        let cookies = || {
            complete
                .headers()
                .get_all("set-cookie")
                .iter()
                .map(|v| v.to_str().unwrap())
        };
        let clear = cookies()
            .find(|v| v.starts_with(&format!("{name}=")))
            .unwrap();
        assert_eq!(clear.contains("; Secure"), case.secure);
        assert!(clear.ends_with("Max-Age=0"));
        let session = cookies().find(|v| v.starts_with("aster_session=")).unwrap();
        assert_eq!(session.contains("; Secure"), case.secure);
    }
}

#[then("HTTPS binding cookies use the host prefix with no Domain attribute")]
fn host_only(world: &mut Contract) {
    let case = world.oidc.transports.iter().find(|c| c.secure).unwrap();
    assert!(case.cookie.starts_with("__Host-aster_oidc_state="));
    assert!(!case.cookie.to_ascii_lowercase().contains("domain="));
}
