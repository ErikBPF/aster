use super::*;

#[tokio::test]
async fn managed_access_rejects_missing_policy() {
    if std::env::var_os("ASTER_ACCESS_TEST_CHILD").is_none() {
        let root = tempfile::tempdir().unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "access_tests::managed_access_rejects_missing_policy",
                "--nocapture",
            ])
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", root.path())
            .env("ASTER_ACCESS_TEST_CHILD", "1")
            .env("ASTER_NOTEBOOK_DIR", root.path().join("notebooks"))
            .env("ASTER_ACCESS_POLICY_FILE", root.path().join("missing.json"))
            .env("ASTER_GRANTS", "alice:west")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let result = build_state(AppConfig {
        bind: String::new(),
        base_path: String::new(),
        engines: vec![],
        catalogs: vec![],
        catalog_bindings: vec![],
        default_engine: None,
        default_catalog: None,
    })
    .await;
    assert!(
        result.is_err_and(|err| err.to_string().contains("access policy")),
        "missing access policy must block startup"
    );
}

const ADMIN: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const USER: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const POLICY: &str = r#"{"version":1,"revision":"r8","groups":{"aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa":{"profile":"admin","catalogs":[],"compute":[],"ai":[]},"bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb":{"profile":"user","catalogs":[],"compute":[],"ai":[{"model":"summary","action":"chat"}]}},"models":{"summary":{"model":"model-one","base_url":"https://example.invalid/v1","token_env":"ASTER_AI_TOKEN_TEST"}}}"#;

#[test]
fn managed_access_validation() {
    let digest = odcs_intake::sha256(POLICY.as_bytes());
    assert!(access::parse(POLICY.as_bytes(), Some(&digest)).is_ok());
    assert!(access::parse(POLICY.as_bytes(), Some("bad")).is_err());
    for (from,to) in [
        ("https:", "http:"), ("example.invalid","x@example.invalid"),
        ("ASTER_AI_TOKEN_TEST","DATABASE_URL"), ("chat","all"), ("admin","root"),
        ("summary\",\"action","unknown\",\"action"),
        ("1,\"revision\"", "2,\"revision\""),
        ("{\"summary\":{", "{\"summary\":{\"model\":\"x\",\"base_url\":\"https://x\",\"token_env\":\"ASTER_AI_TOKEN_X\"},\"summary\":{"),
        (ADMIN,USER),
    ] {
        let invalid = POLICY.replace(from,to);
        assert_ne!(invalid,POLICY);
        assert!(access::parse(invalid.as_bytes(),None).is_err(), "accepted {from}");
    }
}

struct Membership(std::sync::atomic::AtomicUsize);
#[async_trait::async_trait]
impl aster_core::CurrentIdentityProvider for Membership {
    async fn current(&self, id: &str) -> aster_core::Result<aster_core::CurrentIdentity> {
        let group = match self.0.load(std::sync::atomic::Ordering::SeqCst) {
            0 => ADMIN,
            1 => USER,
            _ => return Err(CoreError::Storage("offline".into())),
        };
        Ok(aster_core::CurrentIdentity {
            user_uuid: id.into(),
            active: true,
            roles: vec![Role::Viewer],
            groups: vec![group.into()],
        })
    }
    async fn group_exists(&self, _: &str) -> aster_core::Result<bool> {
        Ok(true)
    }
}

#[tokio::test]
async fn managed_access_admin_and_revocation() {
    use std::sync::atomic::Ordering;
    use tower::ServiceExt;
    if std::env::var_os("ASTER_ACCESS_TEST_CHILD").is_none() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("access.json");
        std::fs::write(&file, POLICY).unwrap();
        let team = root.path().join("team.json");
        std::fs::write(&team,serde_json::json!({"sales":{"member_claim":USER,"maintainer_claim":ADMIN,"allowed_repositories":["owner/repo"]}}).to_string()).unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .env_clear()
            .env("ASTER_TEAM_POLICY_FILE", team)
            .args([
                "--exact",
                "access_tests::managed_access_admin_and_revocation",
                "--nocapture",
            ])
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", root.path())
            .env("ASTER_ACCESS_TEST_CHILD", "1")
            .env("ASTER_NOTEBOOK_MODE", "local")
            .env("ASTER_NOTEBOOK_DIR", root.path().join("notebooks"))
            .env("ASTER_ACCESS_POLICY_FILE", file)
            .env(
                "ASTER_ACCESS_POLICY_SHA256",
                odcs_intake::sha256(POLICY.as_bytes()),
            )
            .env("ASTER_GRANTS", "alice:west")
            .env("ASTER_OIDC_ISSUER", "https://id.example.invalid/")
            .env("ASTER_IDP_USER_UUID_CLAIM", "uuid")
            .env("ASTER_AUTHENTIK_API_ORIGIN", "https://id.example.invalid/")
            .env("ASTER_AUTHENTIK_READ_TOKEN", "disposable")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let mut state = build_state(AppConfig {
        bind: String::new(),
        base_path: "/aster".into(),
        engines: vec![],
        catalogs: vec![],
        catalog_bindings: vec![],
        default_engine: None,
        default_catalog: None,
    })
    .await
    .unwrap();
    assert!(state.shared_models.is_none() && state.current_identity.is_some());
    assert!(!state
        .grants
        .allowed("alice", &EngineId::new("west"))
        .await
        .unwrap());
    let membership = Arc::new(Membership(0.into()));
    Arc::get_mut(&mut state).unwrap().current_identity = Some(membership.clone());
    let session = state
        .sessions
        .create_verified(
            &aster_core::Identity {
                subject: "alice".into(),
                roles: vec![Role::Admin],
                groups: vec![ADMIN.into(), USER.into()],
                user_uuid: Some("cccccccc-cccc-4ccc-8ccc-cccccccccccc".into()),
                display_name: None,
            },
            None,
            now(),
        )
        .await
        .unwrap();
    let router = app(state.clone());
    let call = |path: &str, method: &str| {
        let request = axum::http::Request::builder()
            .method(method)
            .uri(format!("/aster{path}"))
            .header("cookie", format!("aster_session={}", session.sid))
            .header("x-aster-roles", "admin")
            .body(axum::body::Body::empty())
            .unwrap();
        let service = router.clone();
        async move {
            let response = service.oneshot(request).await.unwrap();
            (
                response.status(),
                String::from_utf8(
                    axum::body::to_bytes(response.into_body(), 2 << 20)
                        .await
                        .unwrap()
                        .to_vec(),
                )
                .unwrap(),
            )
        }
    };
    let (status, body) = call("/admin", "GET").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("href=\"/aster/admin\"")
            && body.contains("r8")
            && body.contains("summary / chat")
    );
    assert!(!body.contains("ASTER_AI_TOKEN_TEST") && !body.contains("example.invalid"));
    assert!(!call("/api/admin/shared-models/summary", "DELETE")
        .await
        .0
        .is_success());
    assert_eq!(call("/api/llm", "GET").await.1, "[]");
    membership.0.store(1, Ordering::SeqCst);
    let mut headers = HeaderMap::new();
    headers.insert(
        header::COOKIE,
        format!("aster_session={}", session.sid).parse().unwrap(),
    );
    let (fresh, _) = team_member_session(&state, &headers, "sales")
        .await
        .unwrap();
    assert_eq!(
        fresh.groups,
        vec![USER],
        "team roles must not restore expired groups"
    );
    assert_eq!(call("/admin", "GET").await.0, StatusCode::FORBIDDEN);
    assert_eq!(call("/", "GET").await.0, StatusCode::SEE_OTHER);
    let (status, body) = call("", "GET").await;
    assert_eq!(status, StatusCode::OK);
    assert!(!body.contains("href=\"/aster/admin\"") && !body.contains(ADMIN));
    assert!(call("/api/llm", "GET").await.1.contains("shared/summary"));
    state
        .user_state
        .put_helper("alice", "book", "shared/summary")
        .await
        .unwrap();
    state
        .audit
        .record(&AuditEvent {
            subject: "alice".into(),
            engine: EngineId::new("east"),
            catalog: Some("sales".into()),
            schema: None,
            sql: "SELECT 1".into(),
            latency_ms: 0,
            row_count: 1,
            ok: true,
        })
        .await
        .unwrap();
    assert_eq!(
        ai::selected_helper_scoped(&state, &fresh, "book")
            .await
            .unwrap()
            .as_deref(),
        Some("shared/summary")
    );
    membership.0.store(2, Ordering::SeqCst);
    assert!(!call("/api/llm", "GET").await.0.is_success());
    drop(router);

    // Keep the runtime stores and the same verified session across a policy replacement.
    membership.0.store(1, Ordering::SeqCst);
    let mut replacement: serde_json::Value = serde_json::from_str(POLICY).unwrap();
    replacement["revision"] = serde_json::json!("r9");
    replacement["groups"][USER]["ai"] = serde_json::json!([]);
    let policy = access::parse(&serde_json::to_vec(&replacement).unwrap(), None).unwrap();
    Arc::get_mut(&mut state).unwrap().access = Some(Arc::new(policy));
    let caller = principal(&state, &headers).await.unwrap();
    assert_eq!(
        ai::selected_helper_scoped(&state, &caller, "book")
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        state
            .user_state
            .get_helper("alice", "book")
            .await
            .unwrap()
            .as_deref(),
        Some("shared/summary")
    );
    assert_eq!(state.audit.events().await.unwrap().len(), 1);
}
