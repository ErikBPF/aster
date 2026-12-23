//! Shared router, identity and handshake fixtures for browser and registration checks.
use aster_core::*;
use aster_server::{app, AppState, Metrics};
use axum::{
    body::Body,
    http::{HeaderMap, Request, StatusCode},
    Router,
};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use tower::ServiceExt;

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

pub(super) fn test_state_with_llm(llm: Arc<InMemoryLlm>) -> AppState {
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
        notebooks: Arc::new(NoNotebooks),
        notebook_owners: Arc::new(InMemoryNotebookOwners::default()),
        notebook_write: Arc::new(tokio::sync::Mutex::new(())),
        team_workspaces: None,
        durable_workspaces: None,
        team_git_targets: None,
        llm,
        shared_models: None,
        current_identity: None,
        access: None,
        shared_model_use_enabled: false,
        conversations: Arc::new(InMemoryConversations::default()),
        exchanges: Arc::new(InMemoryExchanges::default()),
        compiled_contracts: None,
        contracts: Arc::new(vec![]),
        http: reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(2))
            .build()
            .unwrap(),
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

#[derive(Default)]
pub(super) struct TrustedIdentity {
    pub(super) exchanges: AtomicUsize,
    pub(super) callback_uri: Option<&'static str>,
}

#[async_trait::async_trait]
impl IdentityProvider for TrustedIdentity {
    fn kind(&self) -> &'static str {
        "test"
    }

    fn callback_uri(&self) -> Option<&str> {
        self.callback_uri
    }

    async fn begin(&self) -> Result<IdentityHandshake> {
        let state = new_sid()?;
        Ok(IdentityHandshake {
            url: format!("https://id.example.invalid/authorize?state={state}"),
            state,
            verifier: "verifier".into(),
            nonce: "nonce".into(),
        })
    }

    async fn complete(&self, code: &str, verifier: &str, nonce: &str) -> Result<Identity> {
        self.exchanges.fetch_add(1, Ordering::SeqCst);
        assert_eq!((verifier, nonce), ("verifier", "nonce"));
        if code != "valid" {
            return Err(CoreError::Unauthorized("exchange refused".into()));
        }
        Ok(Identity {
            subject: "alice".into(),
            roles: vec![Role::Editor],
            groups: vec!["/org/analysts".into()],
            user_uuid: Some("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb".into()),
            display_name: None,
        })
    }
}

pub(super) struct ObservedHandshakes {
    inner: InMemoryHandshakes,
    pub(super) takes: AtomicUsize,
}

#[async_trait::async_trait]
impl HandshakeStore for ObservedHandshakes {
    async fn put(&self, state: &str, payload: &str, now: i64) -> Result<()> {
        self.inner.put(state, payload, now).await
    }
    async fn take(&self, state: &str, now: i64) -> Result<Option<String>> {
        self.takes.fetch_add(1, Ordering::SeqCst);
        self.inner.take(state, now).await
    }
}

pub(super) fn oidc_app(ttl: i64) -> (Router, Arc<TrustedIdentity>, Arc<ObservedHandshakes>) {
    let mut state = test_state_with_llm(Arc::new(InMemoryLlm::new()));
    let identity = Arc::new(TrustedIdentity::default());
    let handshakes = Arc::new(ObservedHandshakes {
        inner: InMemoryHandshakes::new(ttl),
        takes: AtomicUsize::new(0),
    });
    state.identity = Some(identity.clone());
    state.handshakes = handshakes.clone();
    state.dev_login = false;
    (app(Arc::new(state)), identity, handshakes)
}

pub(super) async fn start_oidc(app: &Router) -> (String, HeaderMap) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/login")
                .header("x-forwarded-proto", "http")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    let url = reqwest::Url::parse(response.headers()["location"].to_str().unwrap()).unwrap();
    let state = url
        .query_pairs()
        .find(|(key, _)| key == "state")
        .unwrap()
        .1
        .into_owned();
    (state, response.headers().clone())
}

pub(super) fn binding(headers: &HeaderMap) -> String {
    let cookie = headers
        .get_all("set-cookie")
        .iter()
        .map(|v| v.to_str().unwrap())
        .find(|v| v.starts_with("__Host-aster_oidc_state="))
        .expect("browser binding cookie");
    assert!(cookie.contains("Path=/; HttpOnly; SameSite=Lax; Secure; Max-Age=300"));
    assert!(!cookie.contains("Domain="));
    cookie.split(';').next().unwrap().to_string()
}

pub(super) async fn oidc_callback(
    app: &Router,
    state: &str,
    cookies: Option<&str>,
    suffix: &str,
) -> axum::response::Response {
    let mut request = Request::builder().uri(format!("/callback?state={state}&{suffix}"));
    if let Some(cookies) = cookies {
        request = request.header("cookie", cookies);
    }
    app.clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

pub(super) fn binding_cleared(headers: &HeaderMap) {
    assert!(headers.get_all("set-cookie").iter().any(
        |v| v == "__Host-aster_oidc_state=; Path=/; HttpOnly; SameSite=Lax; Secure; Max-Age=0"
    ));
}
