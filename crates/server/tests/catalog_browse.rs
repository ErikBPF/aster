//! Editor-facing catalog routes against loopback providers. No live credentials.
#[allow(dead_code)]
#[path = "support/oidc.rs"]
mod oidc;
#[allow(dead_code)]
#[path = "../../catalogs/tests/support/quality.rs"]
mod quality;

use aster_catalogs::{CubeCatalog, OpenMetadataCatalog, PolarisCatalog};
use aster_core::{BindingPolicy, Catalog, CatalogBindingConfig, InMemoryLlm};
use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
    Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use quality::Fixture;
use serde_json::{json, Value};
use std::sync::Arc;
use tower::ServiceExt;

fn browser(catalog: impl Catalog + 'static) -> Router {
    let mut state = oidc::test_state_with_llm(Arc::new(InMemoryLlm::new()));
    state.config.catalog_bindings.push(CatalogBindingConfig {
        catalog: catalog.id().to_string(),
        engine: "fixture".into(),
        native_catalog: catalog.id().to_string(),
        policy: BindingPolicy::Unprotected,
    });
    state.catalogs.register(Arc::new(catalog));
    aster_server::app(Arc::new(state))
}

async fn get(app: &Router, path: &str, status: StatusCode) -> String {
    let req = Request::get(path)
        .header("x-aster-subject", "alice")
        .header("x-aster-roles", "editor")
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(req).await.unwrap();
    assert_eq!(response.status(), status, "{path}");
    String::from_utf8(
        to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap()
}

async fn read(app: &Router, path: &str) -> Value {
    serde_json::from_str(&get(app, path, StatusCode::OK).await).unwrap()
}

async fn cube(base: &str) -> (Fixture, Router) {
    let f = Fixture::start(false).await;
    f.respond(&format!("/{base}/v1/meta"), 200, json!({
        "cubes":[{"name":"Orders",
            "measures":[{"name":"Orders.count","type":"count"},{"name":"Orders.total","type":"sum"}],
            "dimensions":[{"name":"Orders.status","type":"string"},{"name":"Orders.placed_at","type":"time"}]}],
        "views":[{"name":"Sales","measures":[],"dimensions":[]}]
    }));
    let app = browser(CubeCatalog::new("cube-local", &f.endpoint, base));
    (f, app)
}

const CUBE_NS: &str = "/api/catalogs/cube-local/namespaces";

#[tokio::test]
async fn cube_meta_namespaces() {
    let (f, app) = cube("cubejs-api").await;
    let names = read(&app, CUBE_NS).await;
    assert_eq!(names.as_array().unwrap().len(), 2);
    assert_eq!(names[0]["name"], "cubes");
    assert_eq!(names[1]["name"], "views");
    assert!(f.requests.lock().unwrap()[0].starts_with("GET /cubejs-api/v1/meta "));
}

#[tokio::test]
async fn cube_tables() {
    let (_f, app) = cube("cubejs-api").await;
    assert_eq!(
        read(&app, &format!("{CUBE_NS}/cubes/tables")).await[0]["name"],
        "Orders"
    );
}

#[tokio::test]
async fn cube_measures_and_dimensions() {
    let (_f, app) = cube("cubejs-api").await;
    let page = read(
        &app,
        "/api/catalog/detail?catalog=cube-local&namespace=cubes&table=Orders",
    )
    .await;
    let columns = page["details"]["columns"].as_array().unwrap();
    let names: Vec<_> = columns
        .iter()
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "Orders.count",
            "Orders.total",
            "Orders.status",
            "Orders.placed_at"
        ]
    );
    assert_eq!(columns[2]["type"], "string");
}

#[tokio::test]
async fn cube_view_tables() {
    let (_f, app) = cube("cubejs-api").await;
    assert_eq!(
        read(&app, &format!("{CUBE_NS}/views/tables")).await[0]["name"],
        "Sales"
    );
}

#[tokio::test]
async fn unknown_cube_is_not_found() {
    let (_f, app) = cube("cubejs-api").await;
    get(&app, "/catalog/cube-local/cubes/Orders", StatusCode::OK).await;
    get(
        &app,
        "/catalog/cube-local/cubes/NotACube",
        StatusCode::NOT_FOUND,
    )
    .await;
}

#[tokio::test]
async fn cube_custom_base_path() {
    let (f, app) = cube("analytics").await;
    read(&app, CUBE_NS).await;
    assert!(f.requests.lock().unwrap()[0].starts_with("GET /analytics/v1/meta "));
}

const OM_NS: &str = "/api/catalogs/om-local/namespaces";
const SALES: &str = "trino.platform.sales";

async fn openmetadata(database: Option<&str>) -> (Fixture, Router) {
    let f = Fixture::start(false).await;
    let schemas = json!({"data":[{"fullyQualifiedName":SALES}]});
    f.respond("/api/v1/databaseSchemas?limit=200", 200, schemas.clone());
    f.respond(
        "/api/v1/databaseSchemas?limit=200&database=trino.platform",
        200,
        schemas,
    );
    f.respond("/api/v1/databases?limit=1", 200, json!({"data":[]}));
    f.respond(
        "/api/v1/tables?limit=200&fields=columns&databaseSchema=trino.platform.sales",
        200,
        json!({"data":[{"name":"orders","columns":[
            {"name":"order_id","dataType":"BIGINT","constraint":"NOT_NULL"},
            {"name":"total","dataType":"DECIMAL","dataTypeDisplay":"DECIMAL(12,2)"},
            {"name":"placed_at","dataType":"TIMESTAMP"}
        ]}]}),
    );
    let app = browser(OpenMetadataCatalog::new(
        "om-local",
        &f.endpoint,
        database.map(str::to_owned),
        None,
    ));
    (f, app)
}

// The dots belong to one opaque namespace, not three nested names.
fn sales_token() -> String {
    format!("~{}", URL_SAFE_NO_PAD.encode(json!([SALES]).to_string()))
}

#[tokio::test]
async fn openmetadata_namespaces() {
    let (f, app) = openmetadata(None).await;
    assert_eq!(read(&app, OM_NS).await[0]["name"], SALES);
    assert!(f.requests.lock().unwrap()[0].starts_with("GET /api/v1/databaseSchemas?"));
}

#[tokio::test]
async fn openmetadata_schema_tables() {
    let (_f, app) = openmetadata(None).await;
    let list = read(&app, &format!("{OM_NS}/{SALES}/tables")).await;
    assert_eq!(list[0]["name"], "orders");
    assert_eq!(list[0]["namespace"], SALES);
}

async fn orders() -> Value {
    let (_f, app) = openmetadata(None).await;
    let path = format!(
        "/api/catalog/detail?catalog=om-local&namespace={}&table=orders",
        sales_token()
    );
    read(&app, &path).await["details"]["columns"].take()
}

#[tokio::test]
async fn openmetadata_required_columns() {
    let columns = orders().await;
    assert_eq!(columns[0]["name"], "order_id");
    assert_eq!(columns[0]["nullable"], false);
    assert_eq!(columns[1]["name"], "total");
    assert_eq!(columns[1]["type"], "DECIMAL(12,2)");
}

#[tokio::test]
async fn openmetadata_unconstrained_column() {
    let columns = orders().await;
    assert_eq!(columns[2]["name"], "placed_at");
    assert_eq!(columns[2]["nullable"], true);
}

#[tokio::test]
async fn openmetadata_database_filter() {
    let (f, app) = openmetadata(Some("trino.platform")).await;
    assert_eq!(read(&app, OM_NS).await[0]["name"], SALES);
    assert!(f.requests.lock().unwrap()[0]
        .starts_with("GET /api/v1/databaseSchemas?limit=200&database=trino.platform "));
}

#[tokio::test]
async fn unknown_openmetadata_table_is_not_found() {
    let (_f, app) = openmetadata(None).await;
    let path = format!("/catalog/om-local/{}", sales_token());
    get(&app, &format!("{path}/orders"), StatusCode::OK).await;
    get(&app, &format!("{path}/nope"), StatusCode::NOT_FOUND).await;
}

#[tokio::test]
async fn openmetadata_anonymous_request() {
    let (f, app) = openmetadata(None).await;
    assert_eq!(read(&app, OM_NS).await[0]["name"], SALES);
    let requests = f.requests.lock().unwrap();
    assert!(!requests.is_empty());
    assert!(requests
        .iter()
        .all(|req| !req.to_ascii_lowercase().contains("authorization:")));
}

#[tokio::test]
async fn unknown_polaris_table_is_not_found() {
    let f = Fixture::start(false).await;
    f.respond(
        "/api/catalog/v1/lake/namespaces/sales/tables",
        200,
        json!({"identifiers":[]}),
    );
    let app = browser(PolarisCatalog::new("polaris", &f.endpoint, "lake"));
    let error = get(
        &app,
        "/catalog/polaris/sales/missing",
        StatusCode::NOT_FOUND,
    )
    .await;
    assert!(error.contains("unknown table"));
    get(&app, "/healthz", StatusCode::OK).await;
}

#[tokio::test]
async fn polaris_outage_is_visible() {
    let app = browser(PolarisCatalog::new("polaris", closed_endpoint(), "lake"));
    unavailable_provider("polaris", app).await;
}

async fn sales_pages() -> (Fixture, Router) {
    let f = Fixture::start(false).await;
    let tables = "/api/catalog/v1/lake/namespaces/sales/tables";
    f.respond(
        tables,
        200,
        json!({"identifiers":[
            {"namespace":["sales"],"name":"orders"},
            {"namespace":["sales"],"name":"customers"}
        ]}),
    );
    f.respond(
        &format!("{tables}/orders"),
        200,
        json!({"metadata":{
            "format-version": 2, "current-schema-id": 1, "schemas":[
                {"type":"struct","schema-id":1,"fields":[
                    {"id":1,"name":"id","type":"bigint","required":true},
                    {"id":2,"name":"total","type":"decimal","required":false}
                ]}
            ]
        }}),
    );
    let app = browser(PolarisCatalog::new("polaris-local", &f.endpoint, "lake"));
    (f, app)
}

#[tokio::test]
async fn catalog_namespace_links_each_table() {
    let (_f, app) = sales_pages().await;
    let page = get(&app, "/catalog/polaris-local/sales", StatusCode::OK).await;
    for name in ["orders", "customers"] {
        assert!(page.contains(&format!(r#"href="/catalog/polaris-local/sales/{name}""#)));
    }
}

#[tokio::test]
async fn catalog_table_renders_columns() {
    let (_f, app) = sales_pages().await;
    let page = get(&app, "/catalog/polaris-local/sales/orders", StatusCode::OK).await;
    for (name, kind) in [("id", "bigint"), ("total", "decimal")] {
        assert!(page.contains(&format!(
            r#"<code>{name}</code></td><td class="muted">{kind}</td>"#
        )));
    }
}

#[tokio::test]
async fn catalog_page_requires_identity() {
    let (_f, app) = sales_pages().await;
    get(&app, "/catalog", StatusCode::OK).await;
    let request = Request::get("/catalog").body(Body::empty()).unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(response.headers()["location"], "/login");
}

async fn unavailable_provider(id: &str, app: Router) {
    let list = read(&app, "/api/catalogs").await;
    assert_eq!(list[0]["id"], id);
    assert_eq!(list[0]["health"], "unavailable");
    let page = get(&app, "/catalog/physical", StatusCode::OK).await;
    assert!(page.contains(id) && page.contains("Physical inventory unavailable"));
    assert!(!page.contains("stack backtrace") && !page.contains("panicked"));
}

fn closed_endpoint() -> String {
    let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    format!("http://{}", socket.local_addr().unwrap())
}

#[tokio::test]
async fn cube_unreachable() {
    let app = browser(CubeCatalog::new(
        "cube-local",
        closed_endpoint(),
        "cubejs-api",
    ));
    unavailable_provider("cube-local", app).await;
}

#[tokio::test]
async fn openmetadata_unreachable() {
    let app = browser(OpenMetadataCatalog::new(
        "om-local",
        closed_endpoint(),
        None,
        None,
    ));
    unavailable_provider("om-local", app).await;
}

// Exercise the shipped page and script together. Namespace discovery is lazy.
async fn catalog_browser(app: Router, case: &str) {
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = socket.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    let output = tokio::process::Command::new("python3")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/support/catalog_pages.py"
        ))
        .arg(format!("http://{address}/catalog"))
        .arg(case)
        .env_remove("PYTHONOPTIMIZE")
        .output()
        .await
        .unwrap();
    server.abort();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8(output.stdout).unwrap().trim(),
        format!("PASS {case}")
    );
}

#[tokio::test]
async fn catalog_page_selects_namespaces() {
    let (f, app) = sales_pages().await;
    f.respond(
        "/api/catalog/v1/lake/namespaces",
        200,
        json!({"namespaces":[["sales"],["inventory"]]}),
    );
    f.respond(
        "/api/catalog/v1/lake/namespaces/inventory/tables",
        200,
        json!({"identifiers":[]}),
    );
    catalog_browser(app, "namespaces").await;
}

#[tokio::test]
async fn catalog_page_reports_outage() {
    let app = browser(PolarisCatalog::new(
        "polaris-local",
        closed_endpoint(),
        "lake",
    ));
    catalog_browser(app, "outage").await;
}

#[tokio::test]
async fn catalog_namespace_hides_registry_membership() {
    let mut state = oidc::test_state_with_llm(Arc::new(InMemoryLlm::new()));
    let f = Fixture::start(false).await;
    state.config.catalog_bindings.push(CatalogBindingConfig {
        catalog: "polaris-local".into(),
        engine: "fixture".into(),
        native_catalog: "lake".into(),
        policy: BindingPolicy::Unprotected,
    });
    for id in ["polaris-local", "restricted"] {
        state
            .catalogs
            .register(Arc::new(PolarisCatalog::new(id, &f.endpoint, "lake")));
    }
    let app = aster_server::app(Arc::new(state));
    let missing = get(&app, "/catalog/nope/sales", StatusCode::FORBIDDEN).await;
    let denied = get(&app, "/catalog/restricted/sales", StatusCode::FORBIDDEN).await;
    assert_eq!(missing, denied);
    assert!(!denied.contains("restricted") && !missing.contains("nope"));
    assert!(f.requests.lock().unwrap().is_empty());
}

#[tokio::test]
async fn reachable_provider_errors_still_degrade_health() {
    let f = Fixture::start(false).await;
    f.respond("/cubejs-api/v1/meta", 200, json!({"cubes": false}));
    f.respond("/api/v1/databases?limit=1", 503, json!({}));
    let cube = CubeCatalog::new("cube-local", &f.endpoint, "cubejs-api");
    let om = OpenMetadataCatalog::new("om-local", &f.endpoint, None, None);
    for app in [browser(cube), browser(om)] {
        assert_eq!(read(&app, "/api/catalogs").await[0]["health"], "degraded");
    }
}
