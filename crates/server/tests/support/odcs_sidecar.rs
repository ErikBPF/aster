use super::request;
use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
    Router,
};
use serde_json::{json, Value};
use std::{fs, path::Path};
use tower::ServiceExt;

const SIDECAR: &str = "semantics/aster_demo/semantics.yaml";
const MEASURES: [&str; 3] = ["order_rows", "total_amount", "average_amount"];

// Keep the sidecar beside the compiled inputs before the server loads the bundle.
pub(super) fn install(root: &Path, target: &Path, pins: &Value) {
    let pin = pins["semantics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["path"] == SIDECAR)
        .unwrap();
    fs::create_dir_all(target.join(SIDECAR).parent().unwrap()).unwrap();
    fs::copy(root.join(SIDECAR), target.join(SIDECAR)).unwrap();
    let bytes = fs::read(target.join(SIDECAR)).unwrap();
    assert_eq!(
        aster_server::odcs_intake::sha256(&bytes),
        pin["sha256"].as_str().unwrap()
    );
    fs::copy(root.join("grants.json"), target.join("grants.json")).unwrap();
}

fn assert_no_sidecar_measures(text: &str) {
    for measure in MEASURES {
        assert!(
            !text.contains(measure),
            "unadmitted sidecar measure {measure} surfaced"
        );
    }
}

pub(super) async fn check(router: &Router, cookie: &str, root: &Path) {
    let sidecar: Value = serde_norway::from_slice(&fs::read(root.join(SIDECAR)).unwrap()).unwrap();
    let orders = sidecar["tables"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["physicalName"] == "orders")
        .unwrap();
    for name in MEASURES {
        assert!(orders["measures"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["name"] == name));
    }
    let contract = &orders["contract"];
    let selection =
        json!({"path":contract["path"], "sha256":contract["sha256"], "object":orders["object"]});
    for method in ["GetContract", "PrepareContractQuery"] {
        let (status, response) = request(router, method, cookie, selection.clone()).await;
        assert_eq!(status, StatusCode::OK, "{method}: {response}");
        let text = response["contextJson"].as_str().unwrap();
        let context: Value = serde_json::from_str(text).unwrap();
        let declared = &context["declared"];
        let object = if method == "GetContract" {
            assert_eq!(declared["id"], contract["id"]);
            assert_eq!(declared["version"], contract["version"]);
            declared
                .pointer(orders["object"].as_str().unwrap())
                .unwrap()
        } else {
            assert_eq!(context["binding"]["physicalName"], "orders");
            declared
        };
        assert!(object["properties"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["physicalName"] == "total"
                && p["semanticType"] == "measure"
                && p["transformLogic"] == "SUM(total)"));
        assert_no_sidecar_measures(text);
    }

    let scope =
        json!({"catalog":sidecar["catalog"], "namespaceSegments":sidecar["namespaceSegments"]});
    let (status, response) = request(router, "ListCatalogInventory", cookie, scope.clone()).await;
    assert_eq!(status, StatusCode::OK, "{response}");
    let text = response["contextJson"].as_str().unwrap();
    let inventory: Value = serde_json::from_str(text).unwrap();
    let entry = inventory["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["physicalName"] == "orders")
        .unwrap();
    assert_eq!(entry["contract"]["artifacts"], json!([selection]));
    assert_eq!(
        entry["semantics"],
        json!({"status":"declared","fields":["customer","placed_at","region","total"]})
    );
    assert_no_sidecar_measures(text);

    let page = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/catalog/inventory")
                .header("cookie", cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(page.status(), StatusCode::OK);
    let html =
        String::from_utf8(to_bytes(page.into_body(), 1 << 20).await.unwrap().to_vec()).unwrap();
    assert!(html.contains("<td>orders</td><td>present</td><td>admitted</td><td>declared</td>"));
    assert_no_sidecar_measures(&html);

    // The legacy catalog renderer is a separate path. Its schema preview is
    // available, but the sidecar does not supply executable measures.
    let mut preview = scope;
    preview["target"] = json!("cube");
    preview["table"] = json!("orders");
    let (status, response) = request(router, "RenderSemantic", cookie, preview).await;
    assert_eq!(status, StatusCode::OK, "{response}");
    let content = response["content"].as_str().unwrap();
    assert!(content.contains("aster_demo.orders") && content.contains("order_id"));
    assert_no_sidecar_measures(content);
}
