use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::health::Health;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EngineId(pub String);

impl EngineId {
    pub fn new(s: impl Into<String>) -> Self {
        Self(s.into())
    }
}

impl std::fmt::Display for EngineId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Stable description of a registered engine instance.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineInfo {
    pub id: EngineId,
    /// Engine family, e.g. "trino", "spark", "starrocks".
    pub kind: String,
    pub endpoint: String,
    /// Routing group this instance belongs to when it sits behind a gateway.
    /// Selecting a pool is then a choice of group, not of host.
    #[serde(default)]
    pub routing_group: Option<String>,
}

/// A short-lived credential issued by the identity provider for this signed-in
/// user. Engines that accept the provider's token validate it themselves; the
/// value never reaches a client or a log line.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineToken {
    pub value: String,
    /// Unix seconds. A token at or past this time is not usable.
    pub expires_at: i64,
}

impl std::fmt::Debug for EngineToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EngineToken")
            .field("value", &"<redacted>")
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

/// The verified caller an engine may act as. `token` is present only for a
/// verified OIDC session whose provider issued a JWT usable by a backend.
#[derive(Clone, PartialEq, Eq)]
pub struct EngineIdentity {
    pub subject: String,
    pub token: Option<EngineToken>,
}

impl std::fmt::Debug for EngineIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EngineIdentity")
            .field("subject", &self.subject)
            .field("token", &self.token)
            .finish()
    }
}

impl EngineIdentity {
    pub fn subject(subject: impl Into<String>) -> Self {
        Self {
            subject: subject.into(),
            token: None,
        }
    }

    /// The token value when it is still valid at `now`; expired credentials
    /// are refused by the caller rather than sent to a backend.
    pub fn valid_token(&self, now: i64) -> Option<&str> {
        self.token
            .as_ref()
            .filter(|token| token.expires_at > now)
            .map(|token| token.value.as_str())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueryRequest {
    pub sql: String,
    pub catalog: Option<String>,
    pub schema: Option<String>,
    pub max_rows: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Column {
    pub name: String,
    #[serde(rename = "type")]
    pub data_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueryResult {
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<serde_json::Value>>,
    pub truncated: bool,
}

/// A query engine instance. Implementations adapt a specific engine's wire
/// protocol; the rest of the application never branches on engine kind.
#[async_trait]
pub trait QueryEngine: Send + Sync {
    fn info(&self) -> &EngineInfo;
    /// Trusted authoring hints, independent of instance names or endpoint URLs.
    fn sql_dialect(&self) -> &'static str {
        "Standard SQL"
    }
    fn identifier_quote(&self) -> char {
        '"'
    }
    /// Whether the engine has a session catalog a bare `schema.table` resolves
    /// against. Trino does; Spark Connect has none, so a default catalog must
    /// not be pushed onto it.
    fn uses_catalog(&self) -> bool {
        true
    }
    async fn health(&self) -> Health;
    async fn execute(&self, request: QueryRequest) -> Result<QueryResult>;
    /// Preview is opt-in and must bound the scan independently of the returned row limit.
    /// A simulation fixture has no compiled contract and requires explicit adapter support.
    fn supports_preview(
        &self,
        _policy: crate::BindingPolicy,
        _descriptor: &crate::TableDescriptor,
        _simulation_fixture: bool,
    ) -> bool {
        false
    }
    async fn execute_preview(
        &self,
        _request: QueryRequest,
        _identity: Option<&EngineIdentity>,
    ) -> Result<QueryResult> {
        Err(crate::CoreError::Unauthorized("preview unavailable".into()))
    }
    /// Protected bindings may use only an adapter that explicitly accepts a
    /// verified session identity and enforces it at the backend. Shared adapters
    /// remain closed until that backend policy is implemented and tested.
    async fn execute_as_verified(
        &self,
        _request: QueryRequest,
        _identity: &EngineIdentity,
    ) -> Result<QueryResult> {
        Err(crate::CoreError::Unauthorized(
            "engine has no authenticated delegation".into(),
        ))
    }
}
