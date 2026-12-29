#[path = "support/ai_context_boundary.rs"]
mod boundary;

#[tokio::test]
async fn denied_metadata_never_reaches_helper() {
    boundary::denied_metadata().await;
}

#[tokio::test]
async fn mixed_unbound_catalogs_are_never_retrieved() {
    boundary::mixed_metadata().await;
}

#[tokio::test]
async fn workspace_index_uses_admitted_snapshot() {
    boundary::workspace_index().await;
}

async fn standalone_sql_context(sql: &str) {
    let capture = boundary::capture().await;
    let mut state = boundary::state(&capture).await;
    boundary::metadata(&mut state, false, false);
    let app = aster_server::app(std::sync::Arc::new(state));
    let (status, response) = boundary::request(
        &app,
        "/api/ai",
        boundary::COOKIE,
        serde_json::json!({"helper":"go","prompt":"Explain this query","sql":sql}),
    )
    .await;
    assert_eq!(status, 200, "{response}");
    let seen = capture.seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    let body = seen[0].to_string();
    assert!(body.contains(sql));
    assert!(!body.contains("CONTRACT_FORBIDDEN"));
}

#[tokio::test]
async fn naming_a_table_does_not_select_its_contract() {
    standalone_sql_context("SELECT * FROM orders").await;
}

#[tokio::test]
async fn unrelated_contracts_stay_out_of_prompts() {
    standalone_sql_context("SELECT * FROM people").await;
}
