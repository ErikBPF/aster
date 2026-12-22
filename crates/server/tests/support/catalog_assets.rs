//! Catalog isolation through Alice's HTTP requests and the public store API.
use super::{catalog_ensure_token, catalog_get_raw, catalog_when_asset, Contract};
use aster_server::catalog_assets::{CatalogAssets, Entity};
use axum::http::StatusCode;
use cucumber::{given, then, when};
use std::{fs, path::Path, process::Command, sync::Arc};

const ORDERS: &str = "table-assets/polaris-local/default/orders/assets";

fn image(root: &Path, dir: &str, name: &str) {
    let dir = root.join(dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(name), "<svg/>").unwrap();
}

async fn setup(world: &mut Contract, seed: fn(&Path)) {
    let (fixture, store) = tokio::task::spawn_blocking(move || {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path().join("checkout");
        assert!(Command::new("git")
            .args(["init", "-q"])
            .arg(&root)
            .status()
            .unwrap()
            .success());
        seed(&root);
        (fixture, CatalogAssets::open(&root).unwrap())
    })
    .await
    .unwrap();
    world.asset_fixture = Some(fixture);
    world.catalog_assets = Some(Arc::new(store));
}

#[given("two visible tables have separate image directories")]
async fn sibling_tables(world: &mut Contract) {
    setup(world, |root| {
        image(root, ORDERS, "orders.svg");
        image(
            root,
            "table-assets/polaris-local/default/customers/assets",
            "customers.svg",
        );
        image(
            root,
            "catalogs/polaris-local/schemas/default/tables/assets",
            "legacy.svg",
        );
    })
    .await;
}

#[given("a table image directory links outside the configured checkout")]
async fn external_images(world: &mut Contract) {
    setup(world, |root| {
        let outside = root.parent().unwrap().join("outside");
        image(&outside, "", "private.svg");
        let dir = root.join(ORDERS);
        fs::create_dir_all(dir.parent().unwrap()).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside, dir).unwrap();
        #[cfg(windows)]
        std::os::windows::fs::symlink_dir(outside, dir).unwrap();
    })
    .await;
}

async fn list(world: &mut Contract, table: &str) {
    catalog_ensure_token(world).await;
    let token = world.catalog_namespace_token.as_ref().unwrap();
    catalog_get_raw(
        world,
        &format!("/api/catalog/detail?catalog=polaris-local&namespace={token}&table={table}"),
    )
    .await;
}

#[when("Alice lists images for one table")]
#[when("Alice lists that table's images")]
async fn list_orders(world: &mut Contract) {
    list(world, "orders").await;
}

#[then("only that table's images are listed")]
async fn isolated(world: &mut Contract) {
    assert_eq!(world.status, Some(StatusCode::OK), "{}", world.body);
    assert_eq!(
        world.json.as_ref().unwrap()["assets"],
        serde_json::json!([{"name":"orders.svg","bytes":6}])
    );
    list(world, "customers").await;
    assert_eq!(world.status, Some(StatusCode::OK), "{}", world.body);
    assert_eq!(
        world.json.as_ref().unwrap()["assets"][0]["name"],
        "customers.svg"
    );
}

#[then("sibling and legacy shared images cannot be read through that table")]
async fn forbidden_images(world: &mut Contract) {
    catalog_when_asset(world, "orders.svg".into()).await;
    assert_eq!(world.status, Some(StatusCode::OK));
    for name in ["customers.svg", "legacy.svg"] {
        catalog_when_asset(world, name.into()).await;
        assert_eq!(world.status, Some(StatusCode::NOT_FOUND));
    }
}

#[then("the request is refused without exposing image names")]
async fn no_leak(world: &mut Contract) {
    assert_eq!(
        world.status,
        Some(StatusCode::BAD_REQUEST),
        "{}",
        world.body
    );
    assert!(!world.body.contains("private.svg"));
}

#[given("a schema namespace contains the segments sales, tables and orders")]
async fn nested_schema(world: &mut Contract) {
    setup(world, |root| {
        image(
            root,
            "catalogs/polaris-local/schemas/sales/tables/orders/assets",
            "schema.svg",
        );
    })
    .await;
}

#[given("table orders belongs to schema sales")]
async fn sales_orders(world: &mut Contract) {
    let store = world.catalog_assets.clone().unwrap();
    tokio::task::spawn_blocking(move || {
        image(
            store.root(),
            "table-assets/polaris-local/sales/orders/assets",
            "table.svg",
        )
    })
    .await
    .unwrap();
}

#[then("the table and schema image directories are distinct")]
async fn distinct_images(world: &mut Contract) {
    let store = world.catalog_assets.clone().unwrap();
    tokio::task::spawn_blocking(move || {
        let schema = Entity::Schema {
            catalog: "polaris-local".into(),
            namespace: vec!["sales".into(), "tables".into(), "orders".into()],
        };
        let table = Entity::Table {
            catalog: "polaris-local".into(),
            namespace: vec!["sales".into()],
            table: "orders".into(),
        };
        for (entity, expected) in [(schema, "schema.svg"), (table, "table.svg")] {
            let assets = store.assets(&entity).unwrap();
            assert_eq!(assets.len(), 1);
            assert_eq!(assets[0].name, expected);
        }
    })
    .await
    .unwrap();
}
