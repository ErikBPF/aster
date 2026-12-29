#[path = "support/odcs_resolution.rs"]
#[allow(dead_code)]
mod support;

#[tokio::test]
async fn unadmitted_sidecar_measures_are_not_runtime_semantics() {
    support::catalog_admission("sidecar").await;
}

#[tokio::test]
async fn inventory_identifies_annotated_fields() {
    support::catalog_admission("fields").await;
}
