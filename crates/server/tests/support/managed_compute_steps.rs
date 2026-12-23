//! Drive managed compute through the HTTP router with verified sessions.
use super::Contract;
use aster_core::*;
use axum::{http::StatusCode, Router};
use cucumber::{given, then, when};
use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    time::{SystemTime, UNIX_EPOCH},
};

use super::backend_identity::{
    fixture_with_sessions, managed_call, CountingCatalog, CountingEngine,
};

const SALES_EAST: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const SALES_PAIR: &[(&str, &str, &str)] = &[(SALES_EAST, "sales", "east")];
const RESEARCH_WEST: &str = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
const PAYROLL: &str = "dddddddd-dddd-4ddd-8ddd-dddddddddddd";

#[derive(Default)]
pub(super) struct Membership {
    pub(super) groups: Vec<String>,
    pub(super) offline: AtomicBool,
}

#[async_trait::async_trait]
impl CurrentIdentityProvider for Membership {
    async fn current(&self, user_uuid: &str) -> Result<CurrentIdentity> {
        if self.offline.load(Ordering::SeqCst) {
            return Err(CoreError::Storage("identity provider offline".into()));
        }
        Ok(CurrentIdentity {
            user_uuid: user_uuid.into(),
            active: true,
            roles: vec![Role::Viewer],
            groups: self.groups.clone(),
        })
    }

    async fn group_exists(&self, id: &str) -> Result<bool> {
        Ok(self.groups.iter().any(|group| group == id))
    }
}

#[derive(Default)]
pub(super) struct Fixture {
    router: Option<Router>,
    sid: String,
    sessions: Option<Arc<InMemorySessions>>,
    preferences: Arc<InMemoryUserState>,
    audit: Arc<InMemoryAudit>,
    membership: Arc<Membership>,
    east: Arc<AtomicUsize>,
    west: Arc<AtomicUsize>,
    response: Option<(StatusCode, Value)>,
}

pub(super) async fn verified_session(
    sessions: &dyn SessionRegistry,
    subject: &str,
    groups: Vec<String>,
) -> String {
    sessions
        .create_verified(
            &Identity {
                subject: subject.into(),
                roles: vec![Role::Viewer],
                groups,
                user_uuid: Some("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb".into()),
                display_name: None,
            },
            None,
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs() as i64,
        )
        .await
        .unwrap()
        .sid
}

impl Fixture {
    async fn start(
        &mut self,
        revision: &str,
        grants: &[(&str, &str, &str)],
        policy: BindingPolicy,
    ) {
        let mut groups = json!({});
        for &(group, catalog, engine) in grants {
            groups[group] = json!({
                "profile": "user", "catalogs": [catalog],
                "compute": [{"catalog": catalog, "engine": engine}], "ai": []
            });
        }
        self.install(revision, grants, policy, groups);
        self.sid = verified_session(
            self.sessions.as_deref().unwrap(),
            "alice",
            self.membership.groups.clone(),
        )
        .await;
    }

    // Replace the router and policy while retaining the independent runtime stores.
    fn install(
        &mut self,
        revision: &str,
        bindings: &[(&str, &str, &str)],
        policy: BindingPolicy,
        groups: Value,
    ) {
        let (app, _, _, sessions, _) = fixture_with_sessions("protected", |state| {
            if let Some(sessions) = &self.sessions {
                state.sessions = sessions.clone();
            }
            state.user_state = self.preferences.clone();
            state.audit = self.audit.clone();
            state.access = Some(Arc::new(
                serde_json::from_value(json!({
                    "version": 1, "revision": revision, "models": {}, "groups": groups
                }))
                .unwrap(),
            ));
            state.current_identity = Some(self.membership.clone());
            state.config.catalog_bindings.clear();
            for (engine, calls) in [("east", &self.east), ("west", &self.west)] {
                state
                    .engines
                    .register(Arc::new(CountingEngine::new(engine, calls.clone())));
            }
            // Every configured target can reach every catalog. Only the grants
            // should remove the cross-pairs from Alice's choices.
            for &(_, catalog, _) in bindings {
                state.catalogs.register(Arc::new(CountingCatalog {
                    id: CatalogId::new(catalog),
                    calls: Default::default(),
                }));
                for &(_, _, engine) in bindings {
                    state.config.catalog_bindings.push(CatalogBindingConfig {
                        catalog: catalog.into(),
                        engine: engine.into(),
                        native_catalog: catalog.into(),
                        policy,
                    });
                }
            }
        });
        self.sessions.get_or_insert(sessions);
        self.router = Some(app);
    }

    fn app(&self) -> &Router {
        self.router.as_ref().unwrap()
    }

    async fn query(&self, catalog: &str, engine: &str) -> (StatusCode, Value) {
        managed_call(
            self.app(),
            &self.sid,
            "/api/query",
            Some(json!({
                "catalog_context": catalog, "engine": engine, "sql": "SELECT 1"
            })),
        )
        .await
    }

    fn assert_no_execution(&self) {
        assert_eq!(self.east.load(Ordering::SeqCst), 0);
        assert_eq!(self.west.load(Ordering::SeqCst), 0);
    }
}

#[given(r#"Alice belongs to "sales-east" and "research-west""#)]
async fn two_groups(world: &mut Contract) {
    world.managed_compute.membership = Arc::new(Membership {
        groups: vec![SALES_EAST.into(), RESEARCH_WEST.into()],
        ..Default::default()
    });
}

#[given(r#"both "east" and "west" are connected to both catalogs"#)]
async fn cross_pairs(world: &mut Contract) {
    world
        .managed_compute
        .start(
            "r8",
            &[
                (SALES_EAST, "sales", "east"),
                (RESEARCH_WEST, "research", "west"),
            ],
            BindingPolicy::Protected,
        )
        .await;
}

#[when(r#"Alice selects "sales""#)]
async fn select_sales(world: &mut Contract) {
    let f = &mut world.managed_compute;
    f.response =
        Some(managed_call(f.app(), &f.sid, "/api/engines?catalog_context=sales", None).await);
}

#[then(r#"only "east" is offered and a direct request for "sales" on "west" is refused"#)]
async fn refuse_cross_pair(world: &mut Contract) {
    let f = &world.managed_compute;
    let (status, offered) = f.response.as_ref().unwrap();
    assert_eq!(*status, StatusCode::OK, "{offered}");
    assert_eq!(offered.as_array().unwrap().len(), 1);
    assert_eq!(offered[0]["id"], "east");
    assert_eq!(f.query("sales", "west").await.0, StatusCode::FORBIDDEN);
    f.assert_no_execution();
}

#[then(r#"Alice can still use "west" for "research""#)]
async fn execute_granted_pair(world: &mut Contract) {
    let f = &world.managed_compute;
    let (status, body) = f.query("research", "west").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["rows"][0][0], "alice");
    assert_eq!(f.west.load(Ordering::SeqCst), 1);
    assert_eq!(f.east.load(Ordering::SeqCst), 0);
}

#[given(r#"Alice has a saved selection for "east" and a session with old group claims"#)]
async fn saved_selection(world: &mut Contract) {
    save_east(&mut world.managed_compute).await;
}

async fn save_east(f: &mut Fixture) {
    Arc::get_mut(&mut f.membership)
        .unwrap()
        .groups
        .push(SALES_EAST.into());
    f.start("r7", SALES_PAIR, BindingPolicy::Protected).await;
    let (status, _) = managed_call(
        f.app(),
        &f.sid,
        "/api/state",
        Some(json!({"engine":"east"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, saved) = managed_call(f.app(), &f.sid, "/api/state", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(saved["engine"], "east");
}

#[when("current membership cannot be verified")]
async fn offline(world: &mut Contract) {
    world
        .managed_compute
        .membership
        .offline
        .store(true, Ordering::SeqCst);
}

#[then(r#"a new request to run on "east" is refused before execution"#)]
async fn refuse_cached_claims(world: &mut Contract) {
    let f = &world.managed_compute;
    let (status, body) = f.query("sales", "east").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"], "current identity unavailable");
    f.assert_no_execution();
}

#[given(
    r#"the only binding for restricted catalog "payroll" uses an unrestricted service identity"#
)]
async fn unprotected(world: &mut Contract) {
    let f = &mut world.managed_compute;
    Arc::get_mut(&mut f.membership)
        .unwrap()
        .groups
        .push(PAYROLL.into());
    f.start(
        "r8",
        &[(PAYROLL, "payroll", "east")],
        BindingPolicy::Unprotected,
    )
    .await;
}

#[when("a caller requests a payroll query")]
async fn payroll(world: &mut Contract) {
    let f = &mut world.managed_compute;
    f.response = Some(f.query("payroll", "east").await);
}

#[then("Aster refuses execution before submitting SQL")]
async fn no_dispatch(world: &mut Contract) {
    let f = &world.managed_compute;
    let (status, body) = f.response.as_ref().unwrap();
    assert_eq!(*status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"], "compute access denied");
    f.assert_no_execution();
}

#[given(r#"Alice has a private preference and a recorded query under "r7""#)]
async fn recorded_query(world: &mut Contract) {
    let f = &mut world.managed_compute;
    save_east(f).await;
    let (status, body) = f.query("sales", "east").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["rows"][0][0], "alice");
    assert_eq!(f.east.load(Ordering::SeqCst), 1);
    assert_eq!(f.audit.len(), 1);
}

#[when(r#"Aster loads "r8" without Alice's former resource grants"#)]
fn replace_policy(world: &mut Contract) {
    // Keep the same group, target and catalog binding. Only the grants change.
    world.managed_compute.install(
        "r8",
        SALES_PAIR,
        BindingPolicy::Protected,
        json!({
            (SALES_EAST): {"profile":"user","catalogs":[],"compute":[],"ai":[]}
        }),
    );
}

#[then("the preference and audit record remain stored")]
async fn retained_state(world: &mut Contract) {
    let f = &world.managed_compute;
    let (status, saved) = managed_call(f.app(), &f.sid, "/api/state", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(saved["engine"], "east");
    let events = f.audit.events().await.unwrap();
    assert_eq!(events.len(), 1);
    let event = &events[0];
    assert!(event.ok);
    assert_eq!(event.subject, "alice");
    assert_eq!(event.catalog.as_deref(), Some("sales"));
    assert_eq!(event.engine, EngineId::new("east"));
    assert_eq!(event.sql, "SELECT 1");
}

#[then("the preference cannot restore access")]
async fn refused_saved_engine(world: &mut Contract) {
    let f = &world.managed_compute;
    let saved = f.preferences.get("alice").await.unwrap().unwrap();
    let (status, body) = f.query("sales", saved.engine.as_deref().unwrap()).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"], "compute access denied");
    assert_eq!(f.east.load(Ordering::SeqCst), 1);
    assert_eq!(f.west.load(Ordering::SeqCst), 0);
    let events = f.audit.events().await.unwrap();
    assert_eq!(events.len(), 2);
    assert!(!events[1].ok);
}
