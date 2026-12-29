//! Exercise directory intake and its consumers through the local server binary.
use reqwest::{Client, StatusCode};
use serde_json::Value;
use std::{fs, time::Duration};
use tokio::process::Command;

const ORDERS: (&str, &str) = (
    "orders.json",
    r#"{"name":"orders","credential":"private-fixture","schema":[{"name":"id","type":"bigint","required":true}]}"#,
);

async fn fetch(files: &[(&str, &str)], path: &str, authenticated: bool) -> (String, String) {
    let root = tempfile::tempdir().unwrap();
    let contracts = root.path().join("contracts");
    fs::create_dir(&contracts).unwrap();
    for (name, text) in files {
        fs::write(contracts.join(name), text).unwrap();
    }
    let addr = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let log_path = root.path().join("server.log");
    let log = fs::File::create(&log_path).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_aster-server"))
        .current_dir(root.path())
        .env_clear()
        .env("TOKIO_WORKER_THREADS", "2")
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("HOME", root.path())
        .env("RUST_LOG", "warn")
        .env("ASTER_BIND", addr.to_string())
        .env("ASTER_METRICS_BIND", "")
        .env("ASTER_NOTEBOOK_DIR", root.path().join("books"))
        .env("ASTER_CONTRACTS_DIR", contracts)
        .env("ASTER_ENGINES", "mock;mock;local")
        .env("ASTER_CATALOGS", "mock;mock;local")
        .env("ASTER_CATALOG_BINDINGS", "mock;mock;mock;unprotected")
        .stdout(log.try_clone().unwrap())
        .stderr(log)
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let client = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    let response = tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            assert!(
                child.try_wait().unwrap().is_none(),
                "server exited during startup"
            );
            let mut request = client.get(format!("http://{addr}{path}"));
            if authenticated {
                request = request
                    .header("x-aster-subject", "alice")
                    .header("x-aster-roles", "editor");
            }
            match request.send().await {
                Ok(response) => break response,
                Err(error) if error.is_connect() => {
                    tokio::time::sleep(Duration::from_millis(50)).await
                }
                Err(error) => panic!("{error}"),
            }
        }
    })
    .await
    .expect("server did not accept requests");
    assert_eq!(
        response.status(),
        if authenticated {
            StatusCode::OK
        } else {
            StatusCode::FORBIDDEN
        }
    );
    let body = response.text().await.unwrap();
    child.kill().await.unwrap();
    (body, fs::read_to_string(log_path).unwrap())
}

#[tokio::test]
async fn contract_page_lists_required_field() {
    let (html, _) = fetch(&[ORDERS], "/contracts", true).await;
    assert!(html.contains("<strong>orders</strong>"));
    let row = html
        .split("</tr>")
        .find(|row| row.contains("<code>id</code>"))
        .unwrap();
    assert!(row.contains(">bigint</td>") && row.contains(">yes</td>"));
}

#[tokio::test]
async fn contract_page_marks_odcs_measure() {
    let odcs = r#"apiVersion: v3.2.0
kind: DataContract
id: orders
name: orders
version: 1.0.0
status: active
schema:
  - name: orders
    logicalType: object
    properties:
      - name: id
        logicalType: integer
      - name: customer
        logicalType: string
        semanticType: dimension
      - name: total
        logicalType: number
        semanticType: measure
"#;
    // The legacy flat format accepts free-form semantic labels.
    let legacy = r#"{"name":"legacy","schema":[{"name":"amount","semanticType":"<untrusted>"}]}"#;
    let (html, _) = fetch(
        &[("orders.odcs.yaml", odcs), ("legacy.json", legacy)],
        "/contracts",
        true,
    )
    .await;
    assert!(html.contains("<strong>orders</strong>"));
    let row = html
        .split("</tr>")
        .find(|row| row.contains("<code>total</code>"))
        .unwrap();
    assert!(row.contains(">measure</td>"), "{row}");
    assert!(html.contains("&lt;untrusted&gt;"));
    assert!(!html.contains("<untrusted>"));
}

fn only_orders(body: &str) {
    let contracts: Vec<Value> = serde_json::from_str(body).unwrap();
    assert_eq!(contracts.len(), 1);
    assert_eq!(contracts[0]["name"], "orders");
}

#[tokio::test]
async fn contract_api_omits_credentials() {
    let (body, _) = fetch(&[ORDERS], "/api/contracts", true).await;
    only_orders(&body);
    assert!(!body.contains("private-fixture") && !body.contains("credential"));
}

#[tokio::test]
async fn contract_api_refuses_anonymous_request() {
    let (body, _) = fetch(&[ORDERS], "/api/contracts", false).await;
    assert!(!body.contains("orders"));
}

#[tokio::test]
async fn broken_contract_warns_and_preserves_valid_files() {
    let (body, log) = fetch(&[ORDERS, ("broken.json", "{")], "/api/contracts", true).await;
    only_orders(&body);
    assert!(log
        .lines()
        .any(|line| line.contains("WARN") && line.contains("skipping contract broken.json")));
}

#[tokio::test]
async fn contract_loader_ignores_unrelated_extensions() {
    let (body, _) = fetch(
        &[ORDERS, ("notes.txt", r#"{"name":"notes"}"#)],
        "/api/contracts",
        true,
    )
    .await;
    only_orders(&body);
}
