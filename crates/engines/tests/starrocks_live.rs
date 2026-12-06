use aster_core::{CoreError, EngineCredential, EngineIdentity, QueryEngine, QueryRequest};
use aster_engines::StarRocksEngine;

/// Opt-in live check against a disposable StarRocks all-in-one container. The
/// runner supplies the endpoint; root with an empty password is the image's
/// development default and must never be used for a standing deployment.
#[tokio::test]
#[ignore]
async fn starrocks_http_sql_returns_rows() {
    let endpoint =
        std::env::var("ASTER_STARROCKS_ENDPOINT").expect("disposable StarRocks endpoint");
    let engine = StarRocksEngine::new(
        "starrocks-live",
        endpoint,
        None,
        Some(EngineCredential {
            username: "root".into(),
            password: String::new(),
        }),
    )
    .expect("valid StarRocks endpoint");
    assert_eq!(engine.health().await, aster_core::Health::Healthy);

    let result = engine
        .execute(QueryRequest {
            sql: "SELECT 1 AS n".into(),
            catalog: None,
            schema: None,
            max_rows: Some(10),
        })
        .await
        .expect("StarRocks HTTP SQL API returns a scalar");
    assert_eq!(result.columns.len(), 1);
    assert_eq!(result.columns[0].name, "n");
    assert_eq!(result.rows, vec![vec![serde_json::json!(1)]]);
    assert!(!result.truncated);

    // A protected binding needs a verified provider token; the Basic credential
    // is not a substitute.
    assert!(matches!(
        engine
            .execute_as_verified(
                QueryRequest {
                    sql: "SELECT 1".into(),
                    catalog: None,
                    schema: None,
                    max_rows: None,
                },
                &EngineIdentity::subject("alice"),
            )
            .await,
        Err(CoreError::Unauthorized(_))
    ));
}
