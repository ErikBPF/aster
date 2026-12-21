use aster_core::{CurrentIdentity, CurrentIdentityProvider, Result, Role};
use aster_server::AppState;
use serde_json::json;
use std::sync::Arc;

const ANALYSTS: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";

struct Membership;

#[async_trait::async_trait]
impl CurrentIdentityProvider for Membership {
    async fn current(&self, user_uuid: &str) -> Result<CurrentIdentity> {
        Ok(CurrentIdentity {
            user_uuid: user_uuid.into(),
            active: true,
            roles: vec![Role::Viewer],
            groups: vec![ANALYSTS.into()],
        })
    }
    async fn group_exists(&self, id: &str) -> Result<bool> {
        Ok(id == ANALYSTS)
    }
}

pub fn enable(state: &mut AppState, catalog: &str, engine: &str) {
    state.current_identity = Some(Arc::new(Membership));
    state.access = Some(Arc::new(
        serde_json::from_value(json!({
            "version": 1, "revision": "r8", "models": {}, "groups": {
                (ANALYSTS): {
                    "profile": "user", "catalogs": [catalog],
                    "compute": [{"catalog": catalog, "engine": engine}], "ai": []
                }
            }
        }))
        .unwrap(),
    ));
}
