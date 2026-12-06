use aster_core::{
    CoreError, EngineIdentity, EngineToken, QueryEngine, QueryRequest, TrinoDelegationConfig,
};
use aster_engines::TrinoEngine;

/// Opt-in live check against a disposable Trino whose JWT authenticator trusts
/// the Authentik issuer. The runner supplies a real Authentik access token; an
/// expired token and a subject mismatch must fail before or at Trino.
#[tokio::test]
#[ignore]
async fn authentik_access_token_reaches_trino_policy() {
    let endpoint = std::env::var("ASTER_AUTHENTIK_TRINO_ENDPOINT").expect("Trino endpoint");
    let ca_file = std::env::var("ASTER_AUTHENTIK_TRINO_CA_FILE").expect("Trino CA file");
    let token = std::env::var("ASTER_AUTHENTIK_TOKEN").expect("Authentik access token");
    let subject = std::env::var("ASTER_AUTHENTIK_SUBJECT").expect("Authentik subject");
    let engine = TrinoEngine::new_authenticated(
        "trino-authentik",
        endpoint,
        None,
        TrinoDelegationConfig {
            token_file: String::new(),
            ca_file,
            passthrough: true,
        },
    )
    .expect("configured passthrough delegation");
    let query = QueryRequest {
        sql: "SELECT orderkey, custkey FROM tpch.tiny.orders ORDER BY orderkey LIMIT 2".into(),
        catalog: Some("tpch".into()),
        schema: Some("tiny".into()),
        max_rows: Some(2),
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let identity = EngineIdentity {
        subject: subject.clone(),
        token: Some(EngineToken {
            value: token,
            expires_at: now + 300,
        }),
    };
    let rows = engine
        .execute_as_verified(query.clone(), &identity)
        .await
        .expect("Authentik token is accepted by Trino");
    assert_eq!(rows.columns.len(), 2);
    assert_eq!(rows.rows.len(), 2);

    // A different subject is not allowed to borrow the token.
    let mismatch = EngineIdentity {
        subject: "not-the-token-subject".into(),
        token: identity.token.clone(),
    };
    assert!(
        engine
            .execute_as_verified(query.clone(), &mismatch)
            .await
            .is_err(),
        "a mismatched subject must not run under the token's policy"
    );

    // An expired token is refused by the adapter before any request.
    let expired = EngineIdentity {
        subject,
        token: Some(EngineToken {
            value: identity.token.unwrap().value,
            expires_at: now - 1,
        }),
    };
    assert!(matches!(
        engine.execute_as_verified(query, &expired).await,
        Err(CoreError::Unauthorized(_))
    ));
}
