#[path = "support/quality.rs"]
mod quality;

#[tokio::test]
async fn polaris_health_shares_oauth_deadline() {
    quality::polaris_health_shares_oauth_deadline().await;
}

#[tokio::test]
async fn polaris_pages_share_bytes_and_elapsed_budget() {
    quality::polaris_pages_share_bytes_and_elapsed_budget().await;
}

#[tokio::test]
async fn iceberg_current_schema_and_pages() {
    quality::iceberg_current_schema_and_pages().await;
}
#[tokio::test]
async fn provider_http_errors_are_not_empty_success() {
    quality::provider_http_errors_are_not_empty_success().await;
}
#[tokio::test]
async fn openmetadata_pages_and_registered_auth() {
    quality::openmetadata_pages_and_registered_auth().await;
}

#[tokio::test]
async fn published_views() {
    quality::published_views().await;
}

#[tokio::test]
async fn lineage_anchors_only_direct_table_edges() {
    quality::lineage_anchors_only_direct_table_edges().await;
}

#[tokio::test]
async fn polaris_declared_lineage() {
    quality::polaris_declared_lineage().await;
}

use aster_catalogs::PolarisCatalog;
use aster_core::{Catalog, TableRef};
use quality::Fixture;
use serde_json::json;

const NAMESPACES: &str = "/api/catalog/v1/lake/namespaces";

#[tokio::test]
async fn polaris_namespace_labels_keep_levels() {
    let f = Fixture::start(false).await;
    f.respond(NAMESPACES, 200, json!({"namespaces":[["sales","eu"]]}));
    let catalog = PolarisCatalog::new("polaris", &f.endpoint, "lake");
    let namespaces = catalog.list_namespaces().await.unwrap();
    assert_eq!(namespaces[0].name, "sales.eu");
    assert_eq!(namespaces[0].segments, ["sales", "eu"]);
}

#[tokio::test]
async fn polaris_tables_keep_namespace() {
    let f = Fixture::start(false).await;
    f.respond(
        &format!("{NAMESPACES}/sales/tables"),
        200,
        json!({"identifiers":[
            {"namespace":["sales"],"name":"orders"},
            {"namespace":["sales"],"name":"customers"}
        ]}),
    );
    let catalog = PolarisCatalog::new("polaris", &f.endpoint, "lake");
    let tables = catalog.list_tables("sales").await.unwrap();
    assert_eq!(
        tables
            .iter()
            .map(|t| (t.namespace.as_str(), t.name.as_str()))
            .collect::<Vec<_>>(),
        [("sales", "orders"), ("sales", "customers")]
    );
}

#[tokio::test]
async fn polaris_columns_keep_schema_order_and_types() {
    let f = Fixture::start(false).await;
    f.respond(
        &format!("{NAMESPACES}/sales/tables/orders"),
        200,
        json!({
            "metadata":{"format-version":2,"current-schema-id":7,"schemas":[
            {"schema-id":7,"type":"struct","fields":[
                {"id":1,"name":"order_id","type":"long","required":true},
                {"id":2,"name":"amount","type":"double","required":false}
            ]}]}
        }),
    );
    let catalog = PolarisCatalog::new("polaris", &f.endpoint, "lake");
    let table = TableRef {
        namespace: "sales".into(),
        namespace_segments: vec!["sales".into()],
        name: "orders".into(),
    };
    let schema = catalog.table_schema(&table).await.unwrap();
    assert_eq!(
        schema
            .columns
            .iter()
            .map(|c| (c.name.as_str(), c.data_type.as_str()))
            .collect::<Vec<_>>(),
        [("order_id", "long"), ("amount", "double")]
    );
}

#[tokio::test]
async fn polaris_sends_configured_bearer() {
    let f = Fixture::start(true).await;
    f.respond(NAMESPACES, 200, json!({"namespaces":[]}));
    let catalog = PolarisCatalog::new("polaris", &f.endpoint, "lake")
        .with_root_certificate(f.certificate.clone())
        .with_token(Some("fixture-token".into()));
    catalog.list_namespaces().await.unwrap();
    let requests = f.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert!(requests[0]
        .lines()
        .any(|l| l.eq_ignore_ascii_case("authorization: Bearer fixture-token")));
}

#[tokio::test]
async fn polaris_exchanges_credentials_before_browsing() {
    let f = Fixture::start(true).await;
    f.respond(
        "/api/catalog/v1/oauth/tokens",
        200,
        json!({"access_token":"fixture-exchanged"}),
    );
    f.respond(NAMESPACES, 200, json!({"namespaces":[]}));
    let catalog = PolarisCatalog::new("polaris", &f.endpoint, "lake")
        .with_root_certificate(f.certificate.clone())
        .with_credential(Some("client:fixture".into()));
    catalog.list_namespaces().await.unwrap();
    let requests = f.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests[0].starts_with("POST /api/catalog/v1/oauth/tokens "));
    assert!(requests[0]
        .lines()
        .any(|l| l.eq_ignore_ascii_case("authorization: Basic Y2xpZW50OmZpeHR1cmU=")));
    assert!(requests[1].starts_with(&format!("GET {NAMESPACES} ")));
    assert!(requests[1]
        .lines()
        .any(|l| l.eq_ignore_ascii_case("authorization: Bearer fixture-exchanged")));
}
