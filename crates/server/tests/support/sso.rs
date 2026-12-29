//! Exercise the browser routes with the same session and handshake stores across requests.
use super::*;

fn with_provider(world: &mut Contract) -> Arc<AppState> {
    let mut state = world.state();
    let config = Arc::get_mut(&mut state).unwrap();
    config.identity = Some(oidc_browser::provider());
    config.dev_login = false;
    state
}

#[given("the server runs without ASTER_OIDC_ISSUER")]
fn no_provider(world: &mut Contract) {
    let state = world.state();
    assert!(state.identity.is_none() && state.dev_login);
    world.scenario_router = Some(app_recorded(state));
}

#[given("no session cookie")]
#[given("no handshake payload is stored for state \"y\"")]
fn empty_store(world: &mut Contract) {
    world.scenario_router = Some(app_recorded(with_provider(world)));
}

#[given("a stored handshake payload for state \"s1\"")]
async fn unrelated_handshake(world: &mut Contract) {
    let state = with_provider(world);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    state
        .handshakes
        .put("s1", "verifier:nonce", now)
        .await
        .unwrap();
    world.scenario_router = Some(app_recorded(state));
}

#[given(
    "a session cookie holding the id of a live session for subject \"alice\" with role \"editor\""
)]
async fn signed_in(world: &mut Contract) {
    mint_verified_session(world, None).await;
    world.scenario_router = Some(app_recorded(with_provider(world)));
    open_index_with_session(world).await;
    assert_eq!(world.status, Some(StatusCode::OK));
    assert!(world.body.contains("signed in as <code>alice</code>"));
}

#[given("a session cookie holding an id that no session uses")]
fn unknown(world: &mut Contract) {
    world.scenario_router = Some(app_recorded(with_provider(world)));
    world.session_cookie = Some(format!("aster_session={}", aster_core::new_sid().unwrap()));
}

async fn request(world: &mut Contract, path: &str) {
    let mut req = world.get(path);
    let callback = path.strip_prefix("/callback?code=x&state=");
    if let Some(state) = callback {
        // A missing browser binding would reject the callback before the store is consulted.
        let binding = format!("__Host-aster_oidc_state={state}");
        req.headers_mut()
            .insert(header::COOKIE, binding.parse().unwrap());
    } else if let Some(cookie) = &world.session_cookie {
        req.headers_mut()
            .insert(header::COOKIE, cookie.parse().unwrap());
    }
    world.send(req).await;
    if callback.is_some() {
        // Missing bindings and rejected provider exchanges also return HTTP 403.
        assert_eq!(
            world.json.as_ref().unwrap()["error"],
            "login attempt expired or already used"
        );
    }
}

#[when(expr = "the browser requests {string}")]
#[when(expr = "the client requests {string}")]
async fn get(world: &mut Contract, path: String) {
    request(world, &path).await;
}

#[when("the same session cookie is reused")]
async fn replay(world: &mut Contract) {
    assert_eq!(world.status, Some(StatusCode::SEE_OTHER));
    assert_eq!(world.location.as_deref(), Some("/login"));
    request(world, "/api/notebooks").await;
}

#[then(expr = "the response is a redirect to {string}")]
async fn redirect(world: &mut Contract, location: String) {
    status_is(world, 303).await;
    location_is(world, location).await;
}

#[then(expr = "the response is {int}")]
async fn status(world: &mut Contract, code: u16) {
    status_is(world, code).await;
}

#[given("a session last used more than ASTER_SESSION_TTL_SECONDS ago")]
async fn idle(world: &mut Contract) {
    let state = world.state();
    let expired = state
        .sessions
        .create("alice", vec![Role::Editor], vec![], None, 1)
        .await
        .unwrap();
    world.session_cookie = Some(format!("aster_session={}", expired.sid));
    world.scenario_router = Some(app_recorded(state));
}

#[given("the session store is unreachable")]
async fn outage(world: &mut Contract) {
    world.fail_sessions = true;
    world.session_cookie = Some(format!("aster_session={}", aster_core::new_sid().unwrap()));
    world.scenario_router = Some(world.build());
}

#[when("the client requests \"/api/notebooks\" with its cookie")]
#[when("the client requests \"/api/notebooks\" with a session cookie")]
async fn with_cookie(world: &mut Contract) {
    let mut req = caller("GET", "/api/notebooks", Some("alice"), "editor", None);
    world
        .send(caller(
            "GET",
            "/api/notebooks",
            Some("alice"),
            "editor",
            None,
        ))
        .await;
    assert_eq!(world.status, Some(StatusCode::OK));
    req.headers_mut().insert(
        header::COOKIE,
        world.session_cookie.as_ref().unwrap().parse().unwrap(),
    );
    world.send(req).await;
}

#[then("the dev identity seam is not used as a fallback")]
fn no_fallback(world: &mut Contract) {
    assert_eq!(
        world.json.as_ref().unwrap()["error"],
        "session store unavailable"
    );
}

#[then("the error identifies an expired session")]
fn expired_session(world: &mut Contract) {
    assert_eq!(world.json.as_ref().unwrap()["error"], "session expired");
}
