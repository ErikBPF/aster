//! Exercise the legacy personal registry through the router's dev identity seam.
use super::*;

const TOKEN: &str = "secret-token";

#[given("the server is running")]
async fn running(w: &mut Contract) {
    w.scenario_router = Some(w.build());
    health(w).await;
    assert_eq!(w.status, Some(StatusCode::OK));
}

#[given(expr = "subject {string} is signed in with role \"editor\"")]
async fn editor(w: &mut Contract, subject: String) {
    list(w, subject).await;
    empty(w);
}

#[when(regex = "^([a-z]+) reads /api/llm$")]
async fn list(w: &mut Contract, subject: String) {
    w.send(caller("GET", "/api/llm", Some(&subject), "editor", None))
        .await;
    assert_eq!(w.status, Some(StatusCode::OK));
}

fn no_token(w: &Contract) {
    for forbidden in [TOKEN, "\"api_key\"", "\"token\""] {
        assert!(!w.body.contains(forbidden), "credential in helper response");
    }
}

#[when(
    regex = r#"^alice puts "([^"]+)" to /api/llm/([^ ]+) with a base url, a model and a token$"#
)]
async fn register(w: &mut Contract, id: String, path_id: String) {
    assert_eq!(path_id, id);
    let body = json!({
        "base_url": format!("https://{id}.invalid/v1"),
        "model": format!("model-{id}"),
        "api_key": TOKEN,
    });
    w.send(caller(
        "PUT",
        &format!("/api/llm/{id}"),
        Some("alice"),
        "editor",
        Some(body),
    ))
    .await;
    assert_eq!(w.status, Some(StatusCode::OK));
    no_token(w);
    assert_eq!(w.json.as_ref().unwrap()["id"], id);
}

#[given("alice has registered \"lab-qwen\" with token \"secret-token\"")]
#[given("alice has registered \"lab-qwen\"")]
async fn registered(w: &mut Contract) {
    register(w, "lab-qwen".into(), "lab-qwen".into()).await;
    list(w, "alice".into()).await;
    single(w);
}

#[then("listing /api/llm reports \"cloud\" and \"lab-qwen\"")]
async fn both(w: &mut Contract) {
    list(w, "alice".into()).await;
    no_token(w);
    let entries = w.json.as_ref().unwrap().as_array().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["id"], "cloud");
    assert_eq!(entries[1]["id"], "lab-qwen");
}

#[then("each entry names its base url and model")]
fn destinations(w: &mut Contract) {
    for entry in w.json.as_ref().unwrap().as_array().unwrap() {
        let id = entry["id"].as_str().unwrap();
        assert_eq!(entry["base_url"], format!("https://{id}.invalid/v1"));
        assert_eq!(entry["model"], format!("model-{id}"));
    }
}

#[then("the response names the base url and model")]
fn single(w: &mut Contract) {
    no_token(w);
    let entries = w.json.as_ref().unwrap().as_array().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["id"], "lab-qwen");
    destinations(w);
}

#[then("the response contains no token")]
fn redacted(w: &mut Contract) {
    no_token(w);
}

#[then("the response lists no helpers")]
fn empty(w: &mut Contract) {
    no_token(w);
    assert_eq!(w.json, Some(json!([])));
}
