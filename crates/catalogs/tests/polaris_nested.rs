//! A nested Polaris catalog lists a namespace's children through the Iceberg
//! REST `?parent=` query and refuses a child that does not extend the parent.
//! A protected catalog keeps failing closed on the child path too.

use aster_catalogs::PolarisCatalog;
use aster_core::{Catalog, CoreError};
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
    /// Answers every request with the supplied body, recording the request line.
    async fn start(body: &'static str) -> Self {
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

    fn request_targets(&self) -> Vec<String> {
        self.requests
            .lock()
            .expect("requests")
            .iter()
            .filter_map(|request| request.split_whitespace().nth(1).map(str::to_string))
            .collect()
    }
}

#[tokio::test]
async fn polaris_lists_child_namespaces_with_the_parent_query() {
    let fixture = Fixture::start(r#"{"namespaces":[["sales","eu"]]}"#).await;
    let catalog = PolarisCatalog::new("polaris", &fixture.endpoint, "lake")
        .with_token(Some("fixture-token".into()));

    let children = catalog
        .list_child_namespaces(&["sales".to_string()])
        .await
        .expect("children");
    assert_eq!(children.len(), 1);
    assert_eq!(children[0].name, "sales.eu");
    assert_eq!(children[0].segments, vec!["sales", "eu"]);

    let targets = fixture.request_targets();
    assert_eq!(
        targets,
        vec!["/api/catalog/v1/lake/namespaces?parent=sales".to_string()],
        "the child listing must carry the parent query"
    );
    assert!(fixture
        .requests
        .lock()
        .expect("requests")
        .iter()
        .any(|request| request
            .to_ascii_lowercase()
            .contains("authorization: bearer fixture-token")));
}

#[tokio::test]
async fn polaris_encodes_a_multipart_parent_with_the_separator() {
    let fixture = Fixture::start(r#"{"namespaces":[["sales","eu","west"]]}"#).await;
    let catalog = PolarisCatalog::new("polaris", &fixture.endpoint, "lake");

    let children = catalog
        .list_child_namespaces(&["sales".to_string(), "eu".to_string()])
        .await
        .expect("children");
    assert_eq!(children[0].name, "sales.eu.west");
    assert_eq!(children[0].segments, vec!["sales", "eu", "west"]);

    let target = fixture
        .request_targets()
        .into_iter()
        .next()
        .expect("one request")
        .to_ascii_lowercase();
    assert!(
        target.starts_with("/api/catalog/v1/lake/namespaces?parent=sales%1feu"),
        "a multipart parent joins with the namespace separator: {target}"
    );
}

#[tokio::test]
async fn polaris_refuses_a_child_that_does_not_extend_the_parent() {
    let fixture = Fixture::start(r#"{"namespaces":[["other"]]}"#).await;
    let catalog = PolarisCatalog::new("polaris", &fixture.endpoint, "lake");
    let error = catalog
        .list_child_namespaces(&["sales".to_string()])
        .await
        .expect_err("a child namespace that does not extend the parent must be refused");
    assert!(error.to_string().contains("child namespace"), "{error}");
}

#[tokio::test]
async fn a_protected_catalog_refuses_child_listing_without_a_session() {
    let fixture = Fixture::start(r#"{"namespaces":[]}"#).await;
    let catalog = PolarisCatalog::new("polaris", &fixture.endpoint, "lake").with_protected(true);
    let error = catalog
        .list_child_namespaces_as(&["sales".to_string()], None)
        .await
        .expect_err("a protected catalog must refuse without a token");
    assert!(matches!(error, CoreError::Unauthorized(_)), "{error}");
    assert!(
        fixture.request_targets().is_empty(),
        "a refused protected child listing must not reach the backend"
    );
}
