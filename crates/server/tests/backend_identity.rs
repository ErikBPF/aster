//! Protected bindings hide metadata and dispatch only verified sessions to an
//! explicitly authenticated engine adapter.

use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc, Mutex,
};

use aster_core::*;
#[path = "support/backend_identity.rs"]
mod backend_identity;
use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
    Router,
};
use backend_identity::{
    fixture_with_sessions, managed_call, send, CountingCatalog, CountingEngine,
};
use serde_json::{json, Value};
use tower::ServiceExt;

fn fixture(policy: &str) -> (Router, Arc<AtomicUsize>, Arc<AtomicUsize>) {
    let (app, engine_calls, catalog_calls, _, _) = fixture_with_sessions(policy, |_| {});
    (app, engine_calls, catalog_calls)
}

async fn call(app: &Router, subject: &str, path: &str, body: Option<Value>) -> (StatusCode, Value) {
    let request = Request::builder()
        .header("x-aster-subject", subject)
        .header("x-aster-roles", "editor");
    send(app, request, path, body).await
}

#[test]
fn catalog_binding_requires_explicit_policy() {
    let missing = json!({"catalog":"lake","engine":"shared","native_catalog":"lake_sql"});
    assert!(serde_json::from_value::<CatalogBindingConfig>(missing).is_err());
}

#[tokio::test]
async fn protected_binding_refuses_rest_connect_and_legacy_queries_before_engine_call() {
    let (app, engine_calls, _) = fixture("protected");
    for subject in ["alice", "bob"] {
        let (status, _) = call(&app, subject, "/api/query", Some(json!({
            "sql":"SELECT * FROM lake_sql.secret_schema.secret_table", "engine":"shared", "catalog_context":"lake"
        }))).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
    let (status, _) = call(
        &app,
        "bob",
        "/api/query",
        Some(json!({
            "sql":"SELECT * FROM lake_sql.secret_schema.secret_table", "engine":"shared"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(&app, "bob", "/api/query", Some(json!({
        "sql":"SELECT * FROM lake_sql.secret_schema.secret_table", "engine":"shared", "catalog":"lake_sql"
    }))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(&app, "bob", "/aster.v1.Aster/RunQuery", Some(json!({
        "sql":"SELECT * FROM lake_sql.secret_schema.secret_table", "engine":"shared", "catalogContext":"lake"
    }))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(engine_calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn protected_binding_metadata_is_hidden_before_catalog_calls() {
    let (app, _, catalog_calls) = fixture("protected");
    let (status, catalogs) = call(&app, "bob", "/api/catalogs", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(catalogs, json!([]));
    let (status, rpc_catalogs) =
        call(&app, "bob", "/aster.v1.Aster/ListCatalogs", Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK);
    assert!(rpc_catalogs["catalogs"]
        .as_array()
        .is_none_or(Vec::is_empty));
    for path in [
        "/api/catalogs/lake/namespaces",
        "/api/catalogs/lake/namespaces/secret_schema/tables",
    ] {
        let (status, _) = call(&app, "bob", path, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
    let (status, _) = call(
        &app,
        "bob",
        "/aster.v1.Aster/ListTables",
        Some(json!({"catalog":"lake","namespace":"secret_schema"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, choices) = call(&app, "bob", "/api/sql/complete?sql=lake.", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(choices, json!([]));
    let (status, _) = call(&app, "bob", "/api/engines?catalog_context=lake", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(&app, "bob", "/api/ai", Some(json!({
        "prompt":"Describe the catalog", "sql":"SELECT * FROM lake_sql.secret_schema.secret_table"
    }))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(catalog_calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn explicitly_unprotected_local_mock_retains_query_and_browse_control() {
    let (app, engine_calls, catalog_calls) = fixture("unprotected");
    let (status, _) = call(
        &app,
        "alice",
        "/api/query",
        Some(json!({
            "sql":"SELECT 1", "engine":"shared", "catalog_context":"lake"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(engine_calls.load(Ordering::SeqCst), 1);
    let (status, catalogs) = call(&app, "alice", "/api/catalogs", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(catalogs[0]["id"], "lake");
    let (status, namespaces) = call(&app, "alice", "/api/catalogs/lake/namespaces", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(namespaces[0]["name"], "secret_schema");
    assert_eq!(catalog_calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn missing_binding_cannot_browse_privileged_catalog_metadata() {
    let (app, _, catalog_calls) = fixture("none");
    let (status, catalogs) = call(&app, "alice", "/api/catalogs", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(catalogs, json!([]));
    let (status, _) = call(&app, "alice", "/api/catalogs/lake/namespaces", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(catalog_calls.load(Ordering::SeqCst), 0);
    let (status, _) = call(&app, "alice", "/api/contracts", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(&app, "alice", "/contracts", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(
        &app,
        "alice",
        "/api/ai",
        Some(json!({
            "prompt":"Describe secret_orders", "sql":"SELECT * FROM secret_orders"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn protected_query_requires_a_live_session_before_authenticated_engine_handoff() {
    let (app, engine_calls, _, sessions, _) = fixture_with_sessions("protected", |_| {});
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let identity = Identity {
        subject: "alice".into(),
        roles: vec![Role::Editor],
        groups: vec![],
        user_uuid: None,
        display_name: None,
    };
    let record = sessions
        .create_verified(&identity, None, now)
        .await
        .unwrap();
    let expired = sessions
        .create_verified(&identity, None, now - 7200)
        .await
        .unwrap();
    let dev_session = sessions
        .create("alice", vec![Role::Editor], vec![], None, now)
        .await
        .unwrap();
    let body = json!({"sql":"SELECT 1", "engine":"shared", "catalog_context":"lake"});
    for cookie in [
        None,
        Some("aster_session=forged".to_string()),
        Some(format!("aster_session={}", expired.sid)),
        Some(format!("aster_session={}", dev_session.sid)),
    ] {
        let mut request = Request::builder()
            .method("POST")
            .uri("/api/query")
            .header("content-type", "application/json")
            .header("x-aster-subject", "alice")
            .header("x-aster-roles", "editor");
        if let Some(cookie) = cookie {
            request = request.header("cookie", cookie);
        }
        let response = app
            .clone()
            .oneshot(request.body(Body::from(body.to_string())).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
    assert_eq!(engine_calls.load(Ordering::SeqCst), 0);

    let request = Request::builder()
        .method("POST")
        .uri("/api/query")
        .header("content-type", "application/json")
        .header("cookie", format!("aster_session={}", record.sid))
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let rows: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 1 << 20).await.unwrap()).unwrap();
    assert_eq!(rows["rows"][0][0], "alice");
    assert_eq!(engine_calls.load(Ordering::SeqCst), 1);

    let request = Request::builder()
        .method("POST")
        .uri("/aster.v1.Aster/RunQuery")
        .header("content-type", "application/json")
        .header("connect-protocol-version", "1")
        .header("cookie", format!("aster_session={}", record.sid))
        .body(Body::from(
            json!({
                "sql":"SELECT 1", "engine":"shared", "catalogContext":"lake"
            })
            .to_string(),
        ))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(engine_calls.load(Ordering::SeqCst), 2);

    sessions.revoke(&record.sid).await.unwrap();
    let request = Request::builder()
        .method("POST")
        .uri("/api/query")
        .header("content-type", "application/json")
        .header("cookie", format!("aster_session={}", record.sid))
        .header("x-aster-subject", "alice")
        .header("x-aster-roles", "editor")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(engine_calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn a_verified_session_forwards_its_engine_token_to_the_protected_adapter() {
    let (app, _, _, sessions, handoff) = fixture_with_sessions("protected", |_| {});
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let identity = Identity {
        subject: "alice".into(),
        roles: vec![Role::Editor],
        groups: vec![],
        user_uuid: None,
        display_name: None,
    };
    let record = sessions
        .create_verified_with_token(
            &identity,
            Some(EngineToken {
                value: "header.payload.signature".into(),
                expires_at: now + 300,
            }),
            None,
            now,
        )
        .await
        .unwrap();
    let request = Request::builder()
        .method("POST")
        .uri("/api/query")
        .header("content-type", "application/json")
        .header("cookie", format!("aster_session={}", record.sid))
        .body(Body::from(
            json!({"sql":"SELECT 1", "engine":"shared", "catalog_context":"lake"}).to_string(),
        ))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let handed_off = handoff.lock().unwrap().clone().expect("engine handoff");
    assert_eq!(handed_off.subject, "alice");
    assert_eq!(
        handed_off.token.as_ref().map(|token| token.value.as_str()),
        Some("header.payload.signature")
    );

    // An expired provider token is not forwarded; a real adapter refuses it.
    let expired = sessions
        .create_verified_with_token(
            &identity,
            Some(EngineToken {
                value: "expired.payload.signature".into(),
                expires_at: now - 1,
            }),
            None,
            now,
        )
        .await
        .unwrap();
    let request = Request::builder()
        .method("POST")
        .uri("/api/query")
        .header("content-type", "application/json")
        .header("cookie", format!("aster_session={}", expired.sid))
        .body(Body::from(
            json!({"sql":"SELECT 1", "engine":"shared", "catalog_context":"lake"}).to_string(),
        ))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        handoff
            .lock()
            .unwrap()
            .clone()
            .expect("engine handoff")
            .token,
        None
    );
}

#[path = "support/managed_compute.rs"]
mod managed_compute;

#[tokio::test]
async fn managed_compute_obeys_exact_pairs_and_ignores_database_grants() {
    for binding in ["protected", "unprotected"] {
        let (app, calls, _, sessions, _) = fixture_with_sessions(binding, |state| {
            managed_compute::enable(state, "lake", "shared");
            state.catalogs.register(Arc::new(CountingCatalog {
                id: CatalogId::new("private"),
                calls: Arc::new(AtomicUsize::new(0)),
            }));
            state.config.catalog_bindings.push(CatalogBindingConfig {
                engine: "west".into(),
                ..state.config.catalog_bindings[0].clone()
            });
            let grants = InMemoryGrants::new();
            grants.grant("alice", "west");
            state.grants = Arc::new(grants);
            state.engines.register(Arc::new(CountingEngine {
                info: EngineInfo {
                    id: EngineId::new("west"),
                    kind: "mock".into(),
                    endpoint: "private".into(),
                    routing_group: None,
                },
                calls: Arc::new(AtomicUsize::new(0)),
                identity: Arc::new(Mutex::new(None)),
            }));
        });
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        let session = sessions
            .create_verified(
                &Identity {
                    subject: "alice".into(),
                    roles: vec![Role::Editor],
                    groups: vec![],
                    user_uuid: Some("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb".into()),
                    display_name: None,
                },
                None,
                now,
            )
            .await
            .unwrap();
        for (path, rpc) in [("/api/query", false), ("/aster.v1.Aster/RunQuery", true)] {
            let (status, _) = managed_call(
                &app,
                &session.sid,
                path,
                Some(json!({"sql":"SELECT 1","engine":"west"})),
            )
            .await;
            assert_eq!(status, StatusCode::FORBIDDEN, "stale grant admitted west");
            let (status, _) =
                managed_call(&app, &session.sid, path, Some(json!({"sql":"SELECT 1"}))).await;
            assert_eq!(
                status,
                if binding == "protected" {
                    StatusCode::OK
                } else {
                    StatusCode::FORBIDDEN
                }
            );
            if binding == "protected" {
                let (list, body) = if rpc {
                    ("/aster.v1.Aster/ListEngines", Some(json!({})))
                } else {
                    ("/api/engines", None)
                };
                let (status, response) = managed_call(&app, &session.sid, list, body).await;
                assert_eq!(status, StatusCode::OK);
                let data = response.to_string();
                assert!(
                    data.contains("shared") && !data.contains("west") && !data.contains("local"),
                    "{data}"
                );
            }
        }
        assert_eq!(
            calls.load(Ordering::SeqCst),
            if binding == "protected" { 2 } else { 0 }
        );
        if binding == "protected" {
            let (status, catalogs) = managed_call(&app, &session.sid, "/api/catalogs", None).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(catalogs.as_array().unwrap().len(), 1);
            assert_eq!(catalogs[0]["id"], "lake");
            let (status, _) =
                managed_call(&app, &session.sid, "/api/catalogs/private/namespaces", None).await;
            assert_eq!(status, StatusCode::FORBIDDEN);
            let (status, detail) =
                managed_call(&app, &session.sid, "/api/catalog/detail?catalog=lake", None).await;
            assert_eq!(status, StatusCode::OK);
            assert!(!detail.to_string().contains("west"), "{detail}");
        }
    }
}
