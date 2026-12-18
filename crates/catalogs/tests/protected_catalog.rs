//! A protected catalog browses with the caller's provider token and refuses
//! without one; an unprotected catalog keeps its own configured credential.

use aster_catalogs::catalog_from_config;
use aster_core::CatalogConfig;
use std::sync::{Arc, Mutex};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    task::JoinHandle,
};

struct Fixture {
    endpoint: String,
    requests: Arc<Mutex<Vec<String>>>,
    task: JoinHandle<()>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Fixture {
    /// Answers every Iceberg namespace listing with one namespace.
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("listen");
        let endpoint = format!("http://{}", listener.local_addr().expect("address"));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let captured = Arc::clone(&requests);
        let task = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let mut request = Vec::new();
                let mut chunk = [0u8; 1024];
                while !request.windows(4).any(|window| window == b"\r\n\r\n") {
                    let Ok(read) = stream.read(&mut chunk).await else {
                        break;
                    };
                    if read == 0 || request.len() > 8192 {
                        break;
                    }
                    request.extend_from_slice(&chunk[..read]);
                }
                captured
                    .lock()
                    .expect("request log")
                    .push(String::from_utf8_lossy(&request).into_owned());
                let body = r#"{"namespaces":[["sales"]]}"#;
                let response = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                let _ = stream.write_all(response.as_bytes()).await;
            }
        });
        Self {
            endpoint,
            requests,
            task,
        }
    }

    fn bearer_seen(&self) -> Vec<String> {
        self.requests
            .lock()
            .expect("requests")
            .iter()
            .filter_map(|request| {
                request.lines().find_map(|line| {
                    line.to_ascii_lowercase()
                        .strip_prefix("authorization: bearer ")
                        .map(str::to_string)
                })
            })
            .collect()
    }
}

fn config(endpoint: &str, token: Option<&str>, protected: bool) -> CatalogConfig {
    CatalogConfig {
        id: "lake".into(),
        kind: "polaris".into(),
        endpoint: endpoint.into(),
        catalog: Some("lake".into()),
        token: token.map(str::to_string),
        credential: None,
        protected,
    }
}

#[tokio::test]
async fn a_protected_catalog_browses_with_the_callers_token() {
    let fixture = Fixture::start().await;
    let catalog = catalog_from_config(&config(&fixture.endpoint, None, true)).expect("register");
    let namespaces = catalog
        .list_namespaces_as(Some("caller-jwt"))
        .await
        .expect("protected browse");
    assert_eq!(namespaces[0].name, "sales");
    assert_eq!(fixture.bearer_seen(), vec!["caller-jwt".to_string()]);
}

#[tokio::test]
async fn the_registered_protected_instance_refuses_without_a_session() {
    let fixture = Fixture::start().await;
    let catalog = catalog_from_config(&config(&fixture.endpoint, None, true)).expect("register");
    let error = catalog
        .list_namespaces_as(None)
        .await
        .expect_err("a protected catalog must refuse without a token");
    assert!(
        matches!(error, aster_core::CoreError::Unauthorized(_)),
        "{error}"
    );
    assert!(
        fixture.requests.lock().expect("requests").is_empty(),
        "a refused protected browse must not reach the backend"
    );
}

#[tokio::test]
async fn an_unprotected_catalog_keeps_its_configured_credential() {
    let fixture = Fixture::start().await;
    let catalog = catalog_from_config(&config(&fixture.endpoint, Some("fixture-token"), false))
        .expect("register");
    catalog
        .list_namespaces_as(Some("caller-jwt"))
        .await
        .expect("unprotected browse");
    assert_eq!(
        fixture.bearer_seen(),
        vec!["fixture-token".to_string()],
        "an unprotected catalog ignores the caller token"
    );
}

#[test]
fn a_protected_catalog_requires_an_adapter_with_passthrough() {
    let mut without_passthrough = config("http://catalog.invalid:8181", None, true);
    without_passthrough.kind = "nessie".into();
    let Err(error) = catalog_from_config(&without_passthrough) else {
        panic!("a protected catalog must refuse an adapter that cannot forward the caller token");
    };
    assert!(error.to_string().contains("passthrough"), "{error}");
}

#[test]
fn a_protected_catalog_rejects_a_server_credential() {
    let with_token = config("http://catalog.invalid:8181", Some("server-token"), true);
    let Err(error) = catalog_from_config(&with_token) else {
        panic!("a protected catalog must refuse a server credential");
    };
    assert!(
        error
            .to_string()
            .contains("must not carry a server credential"),
        "{error}"
    );

    let mut with_credential = config("http://catalog.invalid:8181", None, true);
    with_credential.credential = Some("client:secret".into());
    assert!(
        catalog_from_config(&with_credential).is_err(),
        "a protected catalog must refuse a server credential"
    );
}
