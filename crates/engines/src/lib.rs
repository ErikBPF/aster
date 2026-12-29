//! Query-engine plugins. Each module adapts one engine's wire protocol to the
//! `QueryEngine` trait. Registering a new engine is one module plus one arm in
//! `engine_from_config`.

use std::sync::Arc;
use std::{io::Read, time::Duration};

use aster_core::{
    Column, CoreError, EngineConfig, EngineId, EngineIdentity, EngineInfo, Health, QueryEngine,
    QueryRequest, QueryResult, Result, TrinoDelegationConfig,
};
use async_trait::async_trait;

pub struct TrinoEngine {
    info: EngineInfo,
    client: reqwest::Client,
    delegation: Option<(TrinoDelegationConfig, reqwest::Client)>,
}

impl TrinoEngine {
    pub fn new(
        id: impl Into<String>,
        endpoint: impl Into<String>,
        routing_group: Option<String>,
    ) -> Self {
        Self {
            info: EngineInfo {
                id: EngineId::new(id),
                kind: "trino".into(),
                endpoint: endpoint.into(),
                routing_group,
            },
            client: reqwest::Client::new(),
            delegation: None,
        }
    }

    pub fn new_authenticated(
        id: impl Into<String>,
        endpoint: impl Into<String>,
        routing_group: Option<String>,
        delegation: TrinoDelegationConfig,
    ) -> Result<Self> {
        let endpoint = endpoint.into();
        let url = reqwest::Url::parse(&endpoint)
            .map_err(|_| CoreError::Invalid("invalid protected Trino endpoint".into()))?;
        if url.scheme() != "https"
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || !matches!(url.path(), "" | "/")
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(CoreError::Invalid(
                "invalid protected Trino endpoint".into(),
            ));
        }
        let mut pem = Vec::new();
        std::fs::File::open(&delegation.ca_file)
            .and_then(|file| file.take(65_537).read_to_end(&mut pem))
            .map_err(|_| CoreError::Unauthorized("Trino trust root unavailable".into()))?;
        if pem.len() > 65_536 {
            return Err(CoreError::Unauthorized(
                "Trino trust root unavailable".into(),
            ));
        }
        if !delegation.passthrough && delegation.token_file.is_empty() {
            return Err(CoreError::Invalid(
                "invalid protected Trino endpoint".into(),
            ));
        }
        let certificate = reqwest::Certificate::from_pem(&pem)
            .map_err(|_| CoreError::Unauthorized("Trino trust root unavailable".into()))?;
        let client = reqwest::Client::builder()
            .tls_built_in_root_certs(false)
            .add_root_certificate(certificate)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|_| CoreError::Unauthorized("Trino trust root unavailable".into()))?;
        let mut engine = Self::new(id, endpoint, routing_group);
        engine.delegation = Some((delegation, client));
        Ok(engine)
    }

    fn service_token(delegation: &TrinoDelegationConfig) -> Result<String> {
        let mut token = String::new();
        std::fs::File::open(&delegation.token_file)
            .and_then(|file| file.take(8193).read_to_string(&mut token))
            .map_err(|_| CoreError::Unauthorized("Trino delegation unavailable".into()))?;
        if token.len() > 8192 {
            return Err(CoreError::Unauthorized(
                "Trino delegation unavailable".into(),
            ));
        }
        let token = token.trim_end_matches(['\r', '\n']);
        if token.is_empty() || token.len() > 8192 || token.chars().any(char::is_control) {
            return Err(CoreError::Unauthorized(
                "Trino delegation unavailable".into(),
            ));
        }
        Ok(token.into())
    }

    async fn execute_delegated(
        &self,
        request: QueryRequest,
        identity: &EngineIdentity,
        preview: bool,
    ) -> Result<QueryResult> {
        let Some((delegation, client)) = &self.delegation else {
            return Err(CoreError::Unauthorized(
                "Trino authenticated delegation is not configured".into(),
            ));
        };
        if identity.subject.is_empty()
            || identity.subject.len() > 256
            || identity.subject.chars().any(char::is_control)
        {
            return Err(CoreError::Unauthorized("invalid Trino subject".into()));
        }
        let token = if delegation.passthrough {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_secs() as i64)
                .unwrap_or_default();
            identity
                .valid_token(now)
                .ok_or_else(|| {
                    CoreError::Unauthorized(
                        "verified engine credential is missing or expired".into(),
                    )
                })?
                .to_string()
        } else {
            Self::service_token(delegation)?
        };
        let mut headers = statement_headers(&self.info, &request);
        let user = reqwest::header::HeaderValue::from_str(&identity.subject)
            .map_err(|_| CoreError::Unauthorized("invalid Trino subject".into()))?;
        let mut bearer = reqwest::header::HeaderValue::from_str(&format!("Bearer {token}"))
            .map_err(|_| CoreError::Unauthorized("Trino delegation unavailable".into()))?;
        bearer.set_sensitive(true);
        headers.insert("X-Trino-User", user);
        headers.insert(reqwest::header::AUTHORIZATION, bearer);
        if preview {
            headers.insert(
                "X-Trino-Session",
                PREVIEW_LIMITS.parse().expect("static limits"),
            );
        }
        self.execute_with(request, headers, client, preview).await
    }

    async fn execute_with(
        &self,
        request: QueryRequest,
        headers: reqwest::header::HeaderMap,
        client: &reqwest::Client,
        preview: bool,
    ) -> Result<QueryResult> {
        let base = self.info.endpoint.trim_end_matches('/');
        let max_rows = request.max_rows.unwrap_or(1000);
        let mut budget = preview.then_some(1024 * 1024);
        // Reserve time for DELETE before the preview deadline if a later page stalls.
        let deadline = tokio::time::Instant::now() + Duration::from_millis(4700);
        let mut payload: serde_json::Value = trino_payload(
            client
                .post(format!("{base}/v1/statement"))
                .headers(headers.clone())
                .body(request.sql),
            &mut budget,
        )
        .await?;

        let mut columns: Vec<Column> = Vec::new();
        let mut rows: Vec<Vec<serde_json::Value>> = Vec::new();
        let mut truncated = false;

        loop {
            if columns.is_empty() {
                if let Some(found) = payload.get("columns").and_then(|value| value.as_array()) {
                    columns = found
                        .iter()
                        .map(|column| Column {
                            name: column["name"].as_str().unwrap_or_default().to_string(),
                            data_type: column["type"].as_str().unwrap_or_default().to_string(),
                        })
                        .collect();
                }
            }

            if let Some(error) = payload.get("error") {
                return Err(CoreError::Query(
                    error["message"]
                        .as_str()
                        .unwrap_or("trino error")
                        .to_string(),
                ));
            }

            if let Some(data) = payload.get("data").and_then(|value| value.as_array()) {
                for row in data {
                    if rows.len() >= max_rows {
                        truncated = true;
                        break;
                    }
                    rows.push(row.as_array().cloned().unwrap_or_default());
                }
            }

            let Some(next) = payload.get("nextUri").and_then(|value| value.as_str()) else {
                break;
            };
            let url = engine_endpoint(&self.info, next);
            if truncated {
                let _ = client.delete(url).headers(headers).send().await;
                break;
            }
            let page = trino_payload(client.get(&url).headers(headers.clone()), &mut budget);
            payload = if preview {
                match tokio::time::timeout_at(deadline, page).await {
                    Ok(Ok(next_page)) => next_page,
                    _ => {
                        let _ = client
                            .delete(url)
                            .headers(headers)
                            .timeout(Duration::from_millis(200))
                            .send()
                            .await;
                        return Err(CoreError::Engine("preview page unavailable".into()));
                    }
                }
            } else {
                page.await?
            };
        }

        Ok(QueryResult {
            columns,
            rows,
            truncated,
        })
    }
}

const PREVIEW_LIMITS: &str = "query_max_scan_physical_bytes=64MB,query_max_run_time=5s";

async fn trino_payload(
    request: reqwest::RequestBuilder,
    budget: &mut Option<usize>,
) -> Result<serde_json::Value> {
    let mut response = request
        .send()
        .await
        .map_err(|_| CoreError::Engine("Trino request failed".into()))?;
    if matches!(response.status().as_u16(), 401 | 403) {
        return Err(CoreError::Unauthorized("Trino delegation rejected".into()));
    }
    if !response.status().is_success() {
        return Err(CoreError::Engine(format!(
            "Trino returned HTTP {}",
            response.status().as_u16()
        )));
    }
    if let Some(bytes) = budget {
        let mut buffer = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| CoreError::Engine("preview body failed".into()))?
        {
            *bytes = bytes
                .checked_sub(chunk.len())
                .ok_or_else(|| CoreError::Engine("preview too large".into()))?;
            buffer.extend_from_slice(&chunk);
        }
        return serde_json::from_slice(&buffer)
            .map_err(|_| CoreError::Engine("invalid Trino response".into()));
    }
    response
        .json()
        .await
        .map_err(|_| CoreError::Engine("invalid Trino response".into()))
}

#[async_trait]
impl QueryEngine for TrinoEngine {
    fn sql_dialect(&self) -> &'static str {
        "Trino SQL. Use date_trunc('month', ts) and LIMIT."
    }

    fn info(&self) -> &EngineInfo {
        &self.info
    }

    async fn health(&self) -> Health {
        let url = format!("{}/v1/info", self.info.endpoint.trim_end_matches('/'));
        let request = if let Some((delegation, client)) = &self.delegation {
            if delegation.passthrough {
                // A shared health probe cannot act as a signed-in user. Trino's
                // info endpoint stays readable without a credential.
                client.get(url)
            } else {
                let Ok(token) = Self::service_token(delegation) else {
                    return Health::Unavailable;
                };
                client
                    .get(url)
                    .bearer_auth(token)
                    .header("X-Trino-User", "aster_service")
            }
        } else {
            self.client.get(url)
        };
        match request.send().await {
            Ok(response) if response.status().is_success() => Health::Healthy,
            Ok(_) => Health::Degraded,
            Err(_) => Health::Unavailable,
        }
    }

    fn supports_preview(
        &self,
        policy: aster_core::BindingPolicy,
        descriptor: &aster_core::TableDescriptor,
        simulation_fixture: bool,
    ) -> bool {
        !simulation_fixture
            && self.delegation.is_some()
            && policy == aster_core::BindingPolicy::Protected
            && descriptor.table.namespace_segments.len() == 1
    }

    async fn execute_preview(
        &self,
        request: QueryRequest,
        identity: Option<&EngineIdentity>,
    ) -> Result<QueryResult> {
        let identity =
            identity.ok_or_else(|| CoreError::Unauthorized("verified identity required".into()))?;
        tokio::time::timeout(
            Duration::from_secs(5),
            self.execute_delegated(request, identity, true),
        )
        .await
        .map_err(|_| CoreError::Engine("preview timed out".into()))?
    }

    async fn execute_as_verified(
        &self,
        request: QueryRequest,
        identity: &EngineIdentity,
    ) -> Result<QueryResult> {
        self.execute_delegated(request, identity, false).await
    }

    async fn execute(&self, request: QueryRequest) -> Result<QueryResult> {
        let headers = statement_headers(&self.info, &request);
        self.execute_with(request, headers, &self.client, false)
            .await
    }
}

/// Trino Gateway picks the backend pool from the routing-group header; without
/// it the gateway uses its own default. Catalog and schema are only sent when a
/// cell asked for them, so the coordinator keeps its own defaults otherwise.
fn statement_headers(info: &EngineInfo, request: &QueryRequest) -> reqwest::header::HeaderMap {
    let mut headers = reqwest::header::HeaderMap::new();
    for (name, value) in [
        ("X-Trino-User", Some("aster".to_string())),
        ("X-Trino-Source", Some("aster".to_string())),
        ("X-Trino-Client-Tags", Some("aster".to_string())),
        ("X-Trino-Routing-Group", info.routing_group.clone()),
        ("X-Trino-Catalog", request.catalog.clone()),
        ("X-Trino-Schema", request.schema.clone()),
    ] {
        if let Some(value) = value {
            if let Ok(value) = reqwest::header::HeaderValue::from_str(&value) {
                headers.insert(name, value);
            }
        }
    }
    headers
}

/// Follow-up pages come back as absolute URIs on the coordinator's own address,
/// which is not reachable from (and would bypass) a gateway in front of it. Send
/// them back to the endpoint the engine was configured with.
fn engine_endpoint(info: &EngineInfo, advertised: &str) -> String {
    let base = info.endpoint.trim_end_matches('/');
    match reqwest::Url::parse(advertised) {
        Ok(advertised) => match reqwest::Url::parse(&format!("{base}/")) {
            Ok(mut url) => {
                url.set_path(advertised.path());
                url.set_query(advertised.query());
                url.to_string()
            }
            Err(_) => advertised.to_string(),
        },
        Err(_) => {
            let path = if advertised.starts_with('/') {
                advertised.to_string()
            } else {
                format!("/{advertised}")
            };
            format!("{base}{path}")
        }
    }
}

pub type SparkTokenResolver = Arc<dyn Fn(&str) -> Result<String> + Send + Sync>;

pub struct SparkEngine {
    info: EngineInfo,
    session: tokio::sync::OnceCell<spark_connect::SparkSession>,
    protected_token_for: Option<SparkTokenResolver>,
}

impl SparkEngine {
    pub fn new(
        id: impl Into<String>,
        endpoint: impl Into<String>,
        routing_group: Option<String>,
    ) -> Self {
        Self {
            info: EngineInfo {
                id: EngineId::new(id),
                kind: "spark".into(),
                endpoint: endpoint.into(),
                routing_group,
            },
            session: tokio::sync::OnceCell::new(),
            protected_token_for: None,
        }
    }

    /// Dormant protected transport seam. The production config factory does
    /// not construct this until an authenticated proxy and backend policy are
    /// proven together. The fixture supplies a fresh subject-bound credential.
    pub fn new_authenticated(
        id: impl Into<String>,
        endpoint: impl Into<String>,
        routing_group: Option<String>,
        token_for: SparkTokenResolver,
    ) -> Result<Self> {
        let endpoint = endpoint.into();
        let url = reqwest::Url::parse(&endpoint)
            .map_err(|_| CoreError::Invalid("invalid protected Spark endpoint".into()))?;
        let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "::1"));
        if !matches!(url.scheme(), "https" | "http")
            || (url.scheme() == "http" && !local)
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || !matches!(url.path(), "" | "/")
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(CoreError::Invalid(
                "invalid protected Spark endpoint".into(),
            ));
        }
        let mut engine = Self::new(id, endpoint, routing_group);
        engine.protected_token_for = Some(token_for);
        Ok(engine)
    }

    /// The client connects once per engine and reuses the session; the connect
    /// itself is blocking, so it runs on the blocking pool.
    async fn session(&self) -> Result<&spark_connect::SparkSession> {
        self.session
            .get_or_try_init(|| async {
                let endpoint = connect_url(&self.info.endpoint);
                let session = tokio::task::spawn_blocking(move || {
                    spark_connect::SparkSession::builder()
                        .remote(&endpoint)
                        .get_or_create()
                        .map_err(spark_error)
                })
                .await
                .map_err(|error| CoreError::Engine(error.to_string()))?;
                session
            })
            .await
    }
}

#[async_trait]
impl QueryEngine for SparkEngine {
    fn sql_dialect(&self) -> &'static str {
        "Spark SQL. Fully qualify tables. Use date_trunc('MONTH', ts) and LIMIT."
    }

    fn identifier_quote(&self) -> char {
        '`'
    }

    fn info(&self) -> &EngineInfo {
        &self.info
    }

    /// Spark Connect exposes no session catalog here, so aster must not push its
    /// configured default onto a Spark cell — the engine would refuse it.
    fn uses_catalog(&self) -> bool {
        false
    }

    async fn health(&self) -> Health {
        if self.protected_token_for.is_some() {
            // A shared health session has no verified subject. The protected
            // fixture exercises its credentialed transport on each query.
            return Health::Unavailable;
        }
        // Spark opens its gRPC channel lazily. A cached session says nothing about
        // current reachability. This probe checks TCP only and never runs SQL.
        let Ok(channel) =
            spark_connect_core::ChannelBuilder::parse(&connect_url(&self.info.endpoint))
        else {
            return Health::Unavailable;
        };
        let probe = tokio::net::TcpStream::connect(channel.endpoint());
        match tokio::time::timeout(Duration::from_secs(3), probe).await {
            Ok(Ok(_)) => Health::Healthy,
            _ => Health::Unavailable,
        }
    }

    async fn execute_as_verified(
        &self,
        request: QueryRequest,
        identity: &EngineIdentity,
    ) -> Result<QueryResult> {
        let Some(token_for) = &self.protected_token_for else {
            return Err(CoreError::Unauthorized(
                "Spark authenticated proxy is not configured".into(),
            ));
        };
        let subject = identity.subject.as_str();
        if subject.is_empty() || subject.len() > 256 || subject.chars().any(char::is_control) {
            return Err(CoreError::Unauthorized("invalid Spark subject".into()));
        }
        if std::env::var_os("SPARK_CONNECT_AUTHENTICATE_TOKEN").is_some() {
            return Err(CoreError::Unauthorized(
                "ambient Spark token is forbidden".into(),
            ));
        }
        if request
            .catalog
            .as_deref()
            .is_some_and(|catalog| !catalog.is_empty())
        {
            return Err(CoreError::Invalid(
                "the spark engine has no catalog switching yet".into(),
            ));
        }
        let token = token_for(subject)
            .map_err(|_| CoreError::Unauthorized("Spark proxy credential unavailable".into()))?;
        if token.is_empty() || token.len() > 8192 || token.chars().any(char::is_control) {
            return Err(CoreError::Unauthorized(
                "Spark proxy credential unavailable".into(),
            ));
        }
        let endpoint = connect_url(&self.info.endpoint);
        let subject = url::form_urlencoded::byte_serialize(subject.as_bytes()).collect::<String>();
        let token = url::form_urlencoded::byte_serialize(token.as_bytes()).collect::<String>();
        let separator = if endpoint.ends_with('/') || endpoint.contains(";use_ssl=") {
            ";"
        } else {
            "/;"
        };
        let remote = format!("{endpoint}{separator}user_id={subject};token={token}");
        let sql = request.sql;
        let max_rows = request.max_rows.unwrap_or(1000);
        tokio::task::spawn_blocking(move || {
            let session = spark_connect::SparkSession::builder()
                .remote(&remote)
                .get_or_create()
                .map_err(|_| CoreError::Engine("Spark proxy connection failed".into()))?;
            let result = run_spark_query(&session, &sql, max_rows);
            let _ = session.stop();
            result
        })
        .await
        .map_err(|_| CoreError::Engine("Spark proxy query failed".into()))?
    }

    async fn execute(&self, request: QueryRequest) -> Result<QueryResult> {
        if self.protected_token_for.is_some() {
            return Err(CoreError::Unauthorized(
                "protected Spark cannot use a shared session".into(),
            ));
        }
        if let Some(catalog) = request.catalog.as_deref() {
            if !catalog.is_empty() {
                return Err(CoreError::Invalid(
                    "the spark engine has no catalog switching yet".into(),
                ));
            }
        }
        let session = self.session().await?.clone();
        let sql = request.sql;
        let max_rows = request.max_rows.unwrap_or(1000);
        tokio::task::spawn_blocking(move || run_spark_query(&session, &sql, max_rows))
            .await
            .map_err(|error| CoreError::Engine(error.to_string()))?
    }
}

fn run_spark_query(
    session: &spark_connect::SparkSession,
    sql: &str,
    max_rows: usize,
) -> Result<QueryResult> {
    let frame = session.sql(sql).map_err(spark_error)?;
    let schema = frame.schema().map_err(spark_error)?;
    let columns = match schema {
        spark_connect::types::DataType::Struct { fields } => fields
            .into_iter()
            .map(|field| Column {
                name: field.name,
                data_type: field.data_type.simple_string(),
            })
            .collect(),
        other => {
            return Err(CoreError::Engine(format!(
                "spark returned a non-tabular schema: {other}"
            )))
        }
    };

    // Ask for one row more than the cap so truncation is observable.
    let cap = i32::try_from(max_rows).unwrap_or(i32::MAX - 1);
    let rows = frame
        .limit(cap.saturating_add(1))
        .collect()
        .map_err(spark_error)?;
    let truncated = rows.len() > max_rows;
    let rows = rows
        .into_iter()
        .take(max_rows)
        .map(|row| row.into_values().iter().map(spark_value).collect())
        .collect();

    Ok(QueryResult {
        columns,
        rows,
        truncated,
    })
}

/// Spark values carry their own type; JSON is the wire shape the API already
/// speaks, so the wider types keep their text form rather than losing precision.
fn spark_value(value: &spark_connect::row::Value) -> serde_json::Value {
    use spark_connect::row::Value;
    match value {
        Value::Null => serde_json::Value::Null,
        Value::Bool(value) => (*value).into(),
        Value::Byte(value) => (*value).into(),
        Value::Short(value) => (*value).into(),
        Value::Integer(value) => (*value).into(),
        Value::Long(value) => (*value).into(),
        Value::Float(value) => serde_json::Number::from_f64(f64::from(*value))
            .map_or(serde_json::Value::Null, serde_json::Value::Number),
        Value::Double(value) => serde_json::Number::from_f64(*value)
            .map_or(serde_json::Value::Null, serde_json::Value::Number),
        Value::String(value) => value.clone().into(),
        Value::Binary(value) => {
            use base64::Engine;
            base64::engine::general_purpose::STANDARD
                .encode(value)
                .into()
        }
        Value::Date(days) => format!("{days} days since epoch").into(),
        Value::Timestamp(micros) => format!("{micros} microseconds since epoch").into(),
        Value::Decimal { value, .. } => value.clone().into(),
        Value::List(values) => values.iter().map(spark_value).collect(),
        Value::Map(entries) => entries
            .iter()
            .map(|(key, value)| (key.clone(), spark_value(value)))
            .collect(),
        Value::Struct(fields) => fields
            .iter()
            .map(|(name, value)| (name.clone(), spark_value(value)))
            .collect(),
        Value::Variant { value, .. } => {
            use base64::Engine;
            base64::engine::general_purpose::STANDARD
                .encode(value)
                .into()
        }
    }
}

/// A gRPC-layer failure is a backend problem; anything the server answered with
/// (analysis, parse, runtime) is the caller's statement and is surfaced as such.
fn spark_error(error: spark_connect::SparkError) -> CoreError {
    match error.kind {
        spark_connect_core::error::SparkErrorKind::Connect
        | spark_connect_core::error::SparkErrorKind::ConnectGrpc => {
            CoreError::Engine(error.to_string())
        }
        _ => CoreError::Query(error.to_string()),
    }
}

/// The Spark client speaks its own `sc://host[:port][/;k=v]` connection string,
/// while engine endpoints stay in the http(s) form every other engine uses.
fn connect_url(endpoint: &str) -> String {
    let (secure, authority) = match endpoint.split_once("://") {
        Some(("sc", _)) => return endpoint.to_string(),
        Some(("https", rest)) => (true, rest),
        Some((_, rest)) => (false, rest),
        None => (false, endpoint),
    };
    let authority = authority.trim_end_matches('/');
    if secure {
        format!("sc://{authority}/;use_ssl=true")
    } else {
        format!("sc://{authority}")
    }
}

pub struct StarRocksEngine {
    info: EngineInfo,
    client: reqwest::Client,
    credential: Option<aster_core::EngineCredential>,
}

impl StarRocksEngine {
    pub fn new(
        id: impl Into<String>,
        endpoint: impl Into<String>,
        routing_group: Option<String>,
        credential: Option<aster_core::EngineCredential>,
    ) -> Result<Self> {
        let endpoint = endpoint.into();
        let url = reqwest::Url::parse(&endpoint)
            .map_err(|_| CoreError::Invalid("invalid StarRocks endpoint".into()))?;
        if !matches!(url.scheme(), "http" | "https")
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || !matches!(url.path(), "" | "/")
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(CoreError::Invalid("invalid StarRocks endpoint".into()));
        }
        Ok(Self {
            info: EngineInfo {
                id: EngineId::new(id),
                kind: "starrocks".into(),
                endpoint: endpoint.trim_end_matches('/').to_string(),
                routing_group,
            },
            client: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(60))
                .build()
                .map_err(|_| CoreError::Invalid("invalid StarRocks client".into()))?,
            credential,
        })
    }

    async fn execute_with(
        &self,
        request: QueryRequest,
        credential: Option<&aster_core::EngineCredential>,
        bearer: Option<&str>,
        preview: bool,
    ) -> Result<QueryResult> {
        let catalog = request
            .catalog
            .as_deref()
            .filter(|value| !value.is_empty())
            .unwrap_or("default_catalog");
        let schema = request.schema.as_deref().filter(|value| !value.is_empty());
        let url = starrocks_url(&self.info.endpoint, catalog, schema)?;
        let sql = request.sql.trim_end();
        let sql = if sql.ends_with(';') {
            sql.to_string()
        } else {
            format!("{sql};")
        };
        let mut payload = serde_json::json!({ "query": sql });
        if preview {
            // The lake limit applies to Iceberg partitions, independent of LIMIT.
            payload["sessionVariables"] = serde_json::json!({
                "query_timeout": "5",
                "scan_lake_partition_num_limit": "8",
            });
        }
        let mut builder = self.client.post(url).json(&payload);
        if preview {
            builder = builder.timeout(Duration::from_secs(5));
        }
        if let Some(token) = bearer {
            let mut value = reqwest::header::HeaderValue::from_str(&format!("Bearer {token}"))
                .map_err(|_| CoreError::Unauthorized("StarRocks credential unavailable".into()))?;
            value.set_sensitive(true);
            builder = builder.header(reqwest::header::AUTHORIZATION, value);
        } else if let Some(credential) = credential {
            builder = builder.basic_auth(&credential.username, Some(&credential.password));
        }
        let response = builder
            .send()
            .await
            .map_err(|_| CoreError::Engine("StarRocks request failed".into()))?;
        let status = response.status();
        if matches!(status.as_u16(), 401 | 403) {
            return Err(CoreError::Unauthorized(
                "StarRocks credential rejected".into(),
            ));
        }
        if !status.is_success() {
            // StarRocks reports analyzer/planner failures as HTTP 500 or 400
            // with a JSON `status=FAILED` body. Surface the SQL wording instead
            // of the generic 502 path; an oversized body stays generic.
            let body = read_starrocks_error_body(response)
                .await
                .unwrap_or_default();
            return Err(starrocks_http_error(status.as_u16(), &body));
        }
        let max_rows = request.max_rows.unwrap_or(1000);
        read_starrocks_ndjson(response, max_rows, preview).await
    }
}

/// A StarRocks failure is a statement error when it carries the documented
/// `status=FAILED` JSON; anything else is an engine/transport problem.
fn starrocks_http_error(status: u16, body: &str) -> CoreError {
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(body) {
        if value.get("status").and_then(|status| status.as_str()) == Some("FAILED") {
            let message = value
                .get("msg")
                .and_then(|msg| msg.as_str())
                .unwrap_or("StarRocks query failed")
                .chars()
                .filter(|character| !character.is_control())
                .take(2000)
                .collect::<String>();
            return CoreError::Query(message);
        }
    }
    CoreError::Engine(format!("StarRocks returned HTTP {status}"))
}

/// StarRocks answers `POST /api/v1/catalogs/<catalog>[/databases/<db>]/sql`
/// with newline-delimited JSON. Only SELECT/SHOW/EXPLAIN/KILL are supported by
/// the API; the adapter passes the statement through and maps errors.
fn starrocks_url(base: &str, catalog: &str, schema: Option<&str>) -> Result<String> {
    if !starrocks_segment(catalog) || schema.is_some_and(|value| !starrocks_segment(value)) {
        return Err(CoreError::Invalid(
            "invalid StarRocks catalog or schema".into(),
        ));
    }
    let mut url = reqwest::Url::parse(&format!("{}/", base.trim_end_matches('/')))
        .map_err(|_| CoreError::Invalid("invalid StarRocks endpoint".into()))?;
    {
        let mut segments = url
            .path_segments_mut()
            .map_err(|_| CoreError::Invalid("invalid StarRocks endpoint".into()))?;
        segments.extend(["api", "v1", "catalogs", catalog]);
        if let Some(schema) = schema {
            segments.extend(["databases", schema]);
        }
        segments.push("sql");
    }
    Ok(url.to_string())
}

fn starrocks_segment(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 255
        && value.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.')
        })
}

const STARROCKS_MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;
const STARROCKS_MAX_ERROR_BYTES: usize = 64 * 1024;

/// Read an error body under the byte cap. `None` when the body is larger than
/// the cap, so the caller can fall back to the status-only message.
async fn read_starrocks_error_body(response: reqwest::Response) -> Option<String> {
    use futures::StreamExt;

    let mut stream = response.bytes_stream();
    let mut body = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.ok()?;
        if body.len() + chunk.len() > STARROCKS_MAX_ERROR_BYTES {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    String::from_utf8(body).ok()
}

/// Chunk-fed newline scanner. It never rescans the buffered suffix: an
/// incomplete row may span many chunks, and each byte is examined once.
#[derive(Default)]
struct StarrocksLines {
    pending: Vec<u8>,
    scan_from: usize,
}

impl StarrocksLines {
    fn push(&mut self, chunk: &[u8], mut apply: impl FnMut(&str) -> Result<()>) -> Result<()> {
        self.pending.extend_from_slice(chunk);
        let mut consumed = 0usize;
        let mut search_from = self.scan_from;
        while let Some(relative) = self.pending[search_from..]
            .iter()
            .position(|byte| *byte == b'\n')
        {
            let end = search_from + relative;
            let line = String::from_utf8_lossy(&self.pending[consumed..end]);
            apply(line.trim())?;
            consumed = end + 1;
            search_from = consumed;
        }
        if consumed > 0 {
            self.pending.drain(..consumed);
        }
        // The failed search examined the whole buffered suffix, so the next
        // chunk resumes there instead of rescanning the incomplete row.
        self.scan_from = self.pending.len();
        Ok(())
    }

    fn finish(&mut self, mut apply: impl FnMut(&str) -> Result<()>) -> Result<()> {
        if !self.pending.is_empty() {
            let line = String::from_utf8_lossy(&self.pending);
            apply(line.trim())?;
            self.pending.clear();
            self.scan_from = 0;
        }
        Ok(())
    }
}

async fn read_starrocks_ndjson(
    response: reqwest::Response,
    max_rows: usize,
    preview: bool,
) -> Result<QueryResult> {
    use futures::StreamExt;

    let mut stream = response.bytes_stream();
    let mut lines = StarrocksLines::default();
    let mut columns: Vec<Column> = Vec::new();
    let mut rows: Vec<Vec<serde_json::Value>> = Vec::new();
    let mut truncated = false;
    let mut received = 0usize;

    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| CoreError::Engine("invalid StarRocks response".into()))?;
        received += chunk.len();
        if preview && received > 1024 * 1024 {
            return Err(CoreError::Engine("preview too large".into()));
        }
        if received > STARROCKS_MAX_RESPONSE_BYTES {
            truncated = true;
            break;
        }
        lines.push(&chunk, |line| {
            if line.is_empty() || truncated {
                return Ok(());
            }
            apply_starrocks_line(line, &mut columns, &mut rows, max_rows, &mut truncated)
        })?;
        if truncated {
            break;
        }
    }
    if !truncated {
        lines.finish(|line| {
            if line.is_empty() {
                return Ok(());
            }
            apply_starrocks_line(line, &mut columns, &mut rows, max_rows, &mut truncated)
        })?;
    }
    // Dropping the stream closes the connection, which cancels the query.
    Ok(QueryResult {
        columns,
        rows,
        truncated,
    })
}

fn apply_starrocks_line(
    line: &str,
    columns: &mut Vec<Column>,
    rows: &mut Vec<Vec<serde_json::Value>>,
    max_rows: usize,
    truncated: &mut bool,
) -> Result<()> {
    let value: serde_json::Value = serde_json::from_str(line)
        .map_err(|_| CoreError::Engine("invalid StarRocks response".into()))?;
    if value.get("status").and_then(|status| status.as_str()) == Some("FAILED") {
        let message = value
            .get("msg")
            .and_then(|msg| msg.as_str())
            .unwrap_or("StarRocks query failed")
            .chars()
            .filter(|character| !character.is_control())
            .take(2000)
            .collect::<String>();
        return Err(CoreError::Query(message));
    }
    if let Some(meta) = value.get("meta").and_then(|meta| meta.as_array()) {
        *columns = meta
            .iter()
            .map(|column| Column {
                name: column["name"].as_str().unwrap_or_default().to_string(),
                data_type: column["type"].as_str().unwrap_or_default().to_string(),
            })
            .collect();
    }
    if let Some(data) = value.get("data").and_then(|data| data.as_array()) {
        if rows.len() >= max_rows {
            *truncated = true;
        } else {
            rows.push(data.clone());
        }
    }
    Ok(())
}

#[async_trait]
impl QueryEngine for StarRocksEngine {
    fn sql_dialect(&self) -> &'static str {
        "StarRocks SQL. Use date_trunc('month', ts) and LIMIT."
    }

    fn identifier_quote(&self) -> char {
        '`'
    }

    fn info(&self) -> &EngineInfo {
        &self.info
    }

    async fn health(&self) -> Health {
        let url = format!("{}/api/health", self.info.endpoint.trim_end_matches('/'));
        match self.client.get(url).send().await {
            Ok(response) if response.status().is_success() => Health::Healthy,
            Ok(_) => Health::Degraded,
            Err(_) => Health::Unavailable,
        }
    }

    async fn execute(&self, request: QueryRequest) -> Result<QueryResult> {
        self.execute_with(request, self.credential.as_ref(), None, false)
            .await
    }

    async fn execute_as_verified(
        &self,
        request: QueryRequest,
        identity: &EngineIdentity,
    ) -> Result<QueryResult> {
        self.execute_with(request, None, Some(starrocks_token(identity)?), false)
            .await
    }

    fn supports_preview(
        &self,
        policy: aster_core::BindingPolicy,
        descriptor: &aster_core::TableDescriptor,
        _simulation_fixture: bool,
    ) -> bool {
        policy == aster_core::BindingPolicy::Protected
            && descriptor.format.as_deref() == Some("iceberg")
            && descriptor.table.namespace_segments.len() == 1
    }

    async fn execute_preview(
        &self,
        mut request: QueryRequest,
        identity: Option<&EngineIdentity>,
    ) -> Result<QueryResult> {
        let identity =
            identity.ok_or_else(|| CoreError::Unauthorized("verified identity required".into()))?;
        request.max_rows = Some(request.max_rows.unwrap_or(50).min(50));
        self.execute_with(request, None, Some(starrocks_token(identity)?), true)
            .await
    }
}

fn starrocks_token(identity: &EngineIdentity) -> Result<&str> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or_default();
    identity
        .valid_token(now)
        .filter(|token| !token.trim().is_empty())
        .ok_or_else(|| {
            CoreError::Unauthorized("verified StarRocks credential is missing or expired".into())
        })
}

/// Canned rows for local UI work and for the Keycloak/eval stack, so the shell
/// can be exercised without a cluster. Never register it in a deployment.
pub struct MockEngine {
    info: EngineInfo,
}

impl MockEngine {
    pub fn new(
        id: impl Into<String>,
        endpoint: impl Into<String>,
        routing_group: Option<String>,
    ) -> Self {
        Self {
            info: EngineInfo {
                id: EngineId::new(id),
                kind: "mock".into(),
                endpoint: endpoint.into(),
                routing_group,
            },
        }
    }
}

#[async_trait]
impl QueryEngine for MockEngine {
    fn supports_preview(
        &self,
        policy: aster_core::BindingPolicy,
        descriptor: &aster_core::TableDescriptor,
        _simulation_fixture: bool,
    ) -> bool {
        policy == aster_core::BindingPolicy::Unprotected
            && descriptor.table.namespace_segments == ["aster_demo"]
            && descriptor.table.name == "orders"
    }

    async fn execute_preview(
        &self,
        request: QueryRequest,
        _identity: Option<&EngineIdentity>,
    ) -> Result<QueryResult> {
        self.execute(request).await
    }

    fn info(&self) -> &EngineInfo {
        &self.info
    }

    async fn health(&self) -> Health {
        Health::Healthy
    }

    async fn execute(&self, request: QueryRequest) -> Result<QueryResult> {
        let columns = ["order_id", "customer", "region", "total", "placed_at"];
        let types = ["bigint", "varchar", "varchar", "decimal(12,2)", "timestamp"];
        let rows = [
            [
                "1",
                "Ada Lovelace",
                "eu-west",
                "120.50",
                "2026-09-17 10:00:00",
            ],
            [
                "2",
                "Grace Hopper",
                "us-east",
                "88.00",
                "2026-09-17 11:30:00",
            ],
            ["3", "Alan Turing", "eu-west", "", "2026-09-17 12:05:00"],
            [
                "4",
                "Katherine Johnson",
                "us-east",
                "340.25",
                "2026-09-17 14:10:00",
            ],
            [
                "5",
                "Barbara Liskov",
                "apac",
                "15.75",
                "2026-09-17 15:45:00",
            ],
            [
                "6",
                "Margaret Hamilton",
                "eu-west",
                "999.99",
                "2026-09-17 16:20:00",
            ],
        ];

        let columns = columns
            .iter()
            .zip(types)
            .map(|(name, data_type)| Column {
                name: (*name).into(),
                data_type: data_type.into(),
            })
            .collect();

        // Plain `SELECT 1` (the default cell of a new notebook) answers with the
        // value itself, so the first run of a fresh notebook is not nonsense.
        let sql = request.sql.trim().to_ascii_lowercase();
        if sql.starts_with("select 1") {
            return Ok(QueryResult {
                columns: vec![Column {
                    name: "result".into(),
                    data_type: "integer".into(),
                }],
                rows: vec![vec![serde_json::json!(1)]],
                truncated: false,
            });
        }

        let cap = request.max_rows.unwrap_or(1000);
        let mut result = Vec::new();
        for row in rows {
            if result.len() >= cap {
                break;
            }
            let mut values: Vec<serde_json::Value> = row
                .iter()
                .map(|value| serde_json::Value::String((*value).into()))
                .collect();
            // One null so the renderer's null handling is visible.
            if values[3].as_str() == Some("") {
                values[3] = serde_json::Value::Null;
            }
            result.push(values);
        }

        Ok(QueryResult {
            columns,
            truncated: result.len() < rows.len(),
            rows: result,
        })
    }
}

pub fn engine_from_config(config: &EngineConfig) -> Result<Arc<dyn QueryEngine>> {
    let routing_group = config.routing_group.clone();
    let engine: Arc<dyn QueryEngine> = match config.kind.as_str() {
        "trino" => Arc::new(if let Some(delegation) = &config.delegation {
            TrinoEngine::new_authenticated(
                &config.id,
                &config.endpoint,
                routing_group,
                delegation.clone(),
            )?
        } else {
            TrinoEngine::new(&config.id, &config.endpoint, routing_group)
        }),
        "spark" => Arc::new(SparkEngine::new(
            &config.id,
            &config.endpoint,
            routing_group,
        )),
        "starrocks" => Arc::new(StarRocksEngine::new(
            &config.id,
            &config.endpoint,
            routing_group,
            config.credential.clone(),
        )?),
        // Demo provider: canned rows, for local UI work only.
        "mock" => Arc::new(MockEngine::new(&config.id, &config.endpoint, routing_group)),
        other => return Err(CoreError::Invalid(format!("unknown engine kind: {other}"))),
    };
    Ok(engine)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn preview_bounds() {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut trino = TrinoEngine::new(
            "test",
            format!("http://{}", listener.local_addr().unwrap()),
            None,
        );
        trino.delegation = Some((
            TrinoDelegationConfig {
                token_file: String::new(),
                ca_file: String::new(),
                passthrough: true,
            },
            reqwest::Client::builder().no_proxy().build().unwrap(),
        ));
        use aster_core::BindingPolicy;
        let mut descriptor = aster_core::TableDescriptor {
            table: aster_core::TableRef {
                namespace: "aster_demo".into(),
                namespace_segments: vec!["aster_demo".into()],
                name: "orders".into(),
            },
            schema_available: true,
            format: None,
            base_location: None,
        };
        assert!(!trino.supports_preview(BindingPolicy::Unprotected, &descriptor, false));
        let mock = MockEngine::new("demo", "demo", None);
        assert!(mock.supports_preview(BindingPolicy::Unprotected, &descriptor, false));
        assert!(trino.supports_preview(BindingPolicy::Protected, &descriptor, false));
        assert!(!trino.supports_preview(BindingPolicy::Protected, &descriptor, true));
        descriptor.table.namespace_segments.push("nested".into());
        assert!(!trino.supports_preview(BindingPolicy::Protected, &descriptor, false));
        let request = QueryRequest {
            sql: "SELECT 1".into(),
            catalog: None,
            schema: None,
            max_rows: Some(50),
        };
        assert!(trino.execute_preview(request.clone(), None).await.is_err());
        let identity = EngineIdentity {
            subject: "alice".into(),
            token: Some(aster_core::EngineToken {
                value: "fixture".into(),
                expires_at: i64::MAX,
            }),
        };
        let backend = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut lines = BufReader::new(&mut stream).lines();
            let mut headers = Vec::new();
            while let Some(line) = lines.next_line().await.unwrap() {
                if line.is_empty() {
                    break;
                }
                headers.push(line.to_lowercase());
            }
            assert!(headers.iter().any(|line| line
                == "x-trino-session: query_max_scan_physical_bytes=64mb,query_max_run_time=5s"));
            assert!(headers.iter().any(|line| line == "x-trino-user: alice"));
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}")
                .await
                .unwrap();
        });
        trino
            .execute_preview(request, Some(&identity))
            .await
            .unwrap();
        backend.await.unwrap();
    }

    #[tokio::test]
    async fn starrocks_preview_bounds() {
        use aster_core::{BindingPolicy, EngineToken, TableRef};
        use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut engine = StarRocksEngine::new(
            "fixture",
            format!("http://{}", listener.local_addr().unwrap()),
            None,
            None,
        )
        .unwrap();
        engine.client = reqwest::Client::builder().no_proxy().build().unwrap();
        let mut descriptor = aster_core::TableDescriptor {
            table: TableRef {
                namespace: "sales".into(),
                namespace_segments: vec!["sales".into()],
                name: "orders".into(),
            },
            schema_available: true,
            format: None,
            base_location: None,
        };
        assert!(!engine.supports_preview(BindingPolicy::Protected, &descriptor, false));
        descriptor.format = Some("iceberg".into());
        assert!(engine.supports_preview(BindingPolicy::Protected, &descriptor, false));
        assert!(engine.supports_preview(BindingPolicy::Protected, &descriptor, true));
        assert!(!engine.supports_preview(BindingPolicy::Unprotected, &descriptor, false));
        descriptor.table.namespace_segments.push("nested".into());
        assert!(!engine.supports_preview(BindingPolicy::Protected, &descriptor, false));

        let request = QueryRequest {
            sql: "SELECT id FROM polaris.sales.orders LIMIT 51".into(),
            catalog: Some("polaris".into()),
            schema: None,
            max_rows: None,
        };
        let mut caller = EngineIdentity {
            subject: "alice".into(),
            token: Some(EngineToken {
                value: "fixture".into(),
                expires_at: 0,
            }),
        };
        for identity in [None, Some(&caller)] {
            assert!(matches!(
                engine.execute_preview(request.clone(), identity).await,
                Err(CoreError::Unauthorized(_))
            ));
        }
        caller.token.as_mut().unwrap().expires_at = i64::MAX;
        let backend = tokio::spawn(async move {
            for body in [
                "{\"data\":[1]}\n".repeat(51),
                format!("{{\"data\":[\"{}\"]}}\n", "x".repeat(1024 * 1024)),
            ] {
                let (stream, _) = listener.accept().await.unwrap();
                let mut reader = BufReader::new(stream);
                let mut header = String::new();
                while !header.ends_with("\r\n\r\n") {
                    assert!(reader.read_line(&mut header).await.unwrap() > 0);
                }
                assert!(header.starts_with("POST /api/v1/catalogs/polaris/sql "));
                assert!(header
                    .to_lowercase()
                    .contains("authorization: bearer fixture\r\n"));
                let len = header
                    .to_lowercase()
                    .lines()
                    .find_map(|s| s.strip_prefix("content-length: ")?.parse().ok())
                    .unwrap();
                let mut payload = vec![0; len];
                reader.read_exact(&mut payload).await.unwrap();
                let json: serde_json::Value = serde_json::from_slice(&payload).unwrap();
                assert_eq!(json["sessionVariables"]["query_timeout"], "5");
                assert_eq!(
                    json["sessionVariables"]["scan_lake_partition_num_limit"],
                    "8"
                );
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                let _ = reader.get_mut().write_all(reply.as_bytes()).await;
            }
        });
        let sample = engine
            .execute_preview(request.clone(), Some(&caller))
            .await
            .unwrap();
        assert_eq!(sample.rows.len(), 50);
        assert!(sample.truncated);
        assert!(matches!(
            engine.execute_preview(request, Some(&caller)).await,
            Err(CoreError::Engine(message)) if message == "preview too large"
        ));
        backend.await.unwrap();
    }

    // Return the observed request after one real adapter call. Drain the body
    // before closing so the client receives the response even for a POST.
    async fn respond_once(body: &'static str) -> (String, tokio::task::JoinHandle<String>) {
        use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut reader = BufReader::new(stream);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut headers).await.unwrap() > 0);
            }
            let length: usize = headers
                .to_lowercase()
                .lines()
                .find_map(|line| line.strip_prefix("content-length: ")?.parse().ok())
                .unwrap();
            reader.read_exact(&mut vec![0; length]).await.unwrap();
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            reader.get_mut().write_all(reply.as_bytes()).await.unwrap();
            headers
        });
        (url, server)
    }

    fn loopback_client() -> reqwest::Client {
        reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap()
    }

    fn select_one() -> QueryRequest {
        QueryRequest {
            sql: "SELECT 1".into(),
            catalog: None,
            schema: None,
            max_rows: None,
        }
    }

    #[tokio::test]
    async fn starrocks_http_query() {
        let (url, backend) =
            respond_once("{\"meta\":[{\"name\":\"n\",\"type\":\"INT\"}]}\n{\"data\":[1]}\n").await;
        let mut engine = StarRocksEngine::new("starrocks", url, None, None).unwrap();
        engine.client = loopback_client();
        let result = engine
            .execute(QueryRequest {
                catalog: Some("default_catalog".into()),
                ..select_one()
            })
            .await
            .unwrap();
        assert!(backend
            .await
            .unwrap()
            .starts_with("POST /api/v1/catalogs/default_catalog/sql "));
        assert_eq!(result.columns.len(), 1);
        assert_eq!(result.columns[0].name, "n");
        assert_eq!(result.columns[0].data_type, "INT");
        assert_eq!(result.rows, vec![vec![serde_json::json!(1)]]);
    }

    #[tokio::test]
    async fn trino_passthrough_uses_current_token() {
        use aster_core::EngineToken;
        let (url, backend) = respond_once("{}").await;
        // Inject a loopback transport just as the preview test does. Production
        // initialization separately requires a protected HTTPS endpoint and CA.
        let mut engine = TrinoEngine::new("adhoc", url, None);
        engine.delegation = Some((
            TrinoDelegationConfig {
                token_file: String::new(),
                ca_file: String::new(),
                passthrough: true,
            },
            loopback_client(),
        ));
        let mut caller = EngineIdentity {
            subject: "alice".into(),
            token: None,
        };
        for token in [
            None,
            Some(EngineToken {
                value: "expired".into(),
                expires_at: 0,
            }),
        ] {
            caller.token = token;
            assert!(matches!(
                engine.execute_as_verified(select_one(), &caller).await,
                Err(CoreError::Unauthorized(_))
            ));
        }
        caller.token = Some(EngineToken {
            value: "fixture".into(),
            expires_at: i64::MAX,
        });
        engine
            .execute_as_verified(select_one(), &caller)
            .await
            .unwrap();
        let headers = backend.await.unwrap();
        assert!(headers.starts_with("POST /v1/statement "));
        assert!(headers
            .lines()
            .any(|line| line == "authorization: Bearer fixture"));
        assert!(headers.lines().any(|line| line == "x-trino-user: alice"));
    }

    fn engine_config(kind: &str) -> EngineConfig {
        EngineConfig {
            id: "engine-1".into(),
            kind: kind.into(),
            endpoint: "http://engine.invalid:8080".into(),
            routing_group: None,
            delegation: None,
            credential: None,
        }
    }

    #[test]
    fn every_declared_kind_resolves_to_a_provider() {
        for kind in ["trino", "spark", "starrocks", "mock"] {
            let engine = engine_from_config(&engine_config(kind)).expect(kind);
            assert_eq!(engine.info().kind, kind);
        }
    }

    #[tokio::test]
    async fn the_mock_engine_returns_rows_and_honours_the_row_cap() {
        let engine = engine_from_config(&engine_config("mock")).expect("mock");
        let request = |max_rows| QueryRequest {
            sql: "select * from orders".into(),
            catalog: None,
            schema: None,
            max_rows,
        };

        let full = engine.execute(request(None)).await.expect("rows");
        assert_eq!(full.columns.len(), 5);
        assert_eq!(full.rows.len(), 6);
        assert_eq!(full.rows[2][3], serde_json::Value::Null);
        assert!(!full.truncated);

        let capped = engine.execute(request(Some(2))).await.expect("rows");
        assert_eq!(capped.rows.len(), 2);
        assert!(capped.truncated);

        let scalar = engine
            .execute(QueryRequest {
                sql: "SELECT 1".into(),
                ..request(None)
            })
            .await
            .expect("row");
        assert_eq!(scalar.columns[0].name, "result");
        assert_eq!(scalar.rows, vec![vec![serde_json::json!(1)]]);
    }

    #[test]
    fn routing_group_becomes_a_gateway_header() {
        let scoped = EngineInfo {
            id: EngineId::new("adhoc"),
            kind: "trino".into(),
            endpoint: "http://gw:8080".into(),
            routing_group: Some("adhoc".into()),
        };
        assert_eq!(
            statement_headers(&scoped, &select_one())["x-trino-routing-group"],
            "adhoc"
        );
    }

    #[test]
    fn standalone_omits_routing_group() {
        let plain = TrinoEngine::new("standalone", "http://gw:8080", None);
        let headers = statement_headers(plain.info(), &select_one());
        assert!(headers.get("x-trino-routing-group").is_none());
        assert_eq!(headers["x-trino-user"], "aster");
        assert_eq!(headers["x-trino-source"], "aster");
    }

    #[test]
    fn catalog_and_schema_are_sent_only_when_asked_for() {
        let info = EngineInfo {
            id: EngineId::new("adhoc"),
            kind: "trino".into(),
            endpoint: "http://engine.invalid:8080".into(),
            routing_group: None,
        };
        let scoped = QueryRequest {
            sql: "select 1".into(),
            catalog: Some("tpch".into()),
            schema: Some("tiny".into()),
            max_rows: None,
        };
        let headers = statement_headers(&info, &scoped);
        assert_eq!(headers["x-trino-catalog"], "tpch");
        assert_eq!(headers["x-trino-schema"], "tiny");

        let unscoped = QueryRequest {
            catalog: None,
            schema: None,
            ..scoped
        };
        let headers = statement_headers(&info, &unscoped);
        assert!(headers.get("x-trino-catalog").is_none());
        assert!(headers.get("x-trino-schema").is_none());
    }

    #[test]
    fn spark_values_keep_their_type_on_the_wire() {
        use spark_connect::row::Value;

        assert_eq!(spark_value(&Value::Null), serde_json::Value::Null);
        assert_eq!(spark_value(&Value::Bool(true)), serde_json::json!(true));
        assert_eq!(spark_value(&Value::Long(42)), serde_json::json!(42));
        assert_eq!(spark_value(&Value::Double(1.5)), serde_json::json!(1.5));
        assert_eq!(
            spark_value(&Value::Timestamp(1_700_000_000_123_456)),
            "1700000000123456 microseconds since epoch"
        );
        assert_eq!(spark_value(&Value::String("ada".into())), "ada");
        assert_eq!(
            spark_value(&Value::Decimal {
                value: "12.30".into(),
                precision: Some(12),
                scale: Some(2),
            }),
            "12.30"
        );
        assert_eq!(
            spark_value(&Value::Binary(vec![1, 2, 3])),
            // Standard base64, as Spark's own JSON encoding uses.
            "AQID"
        );
        assert_eq!(
            spark_value(&Value::List(vec![Value::Long(1), Value::Null])),
            serde_json::json!([1, null])
        );
        assert_eq!(
            spark_value(&Value::Struct(vec![("n".into(), Value::Long(2))])),
            serde_json::json!({"n": 2})
        );
    }

    #[test]
    fn spark_endpoints_become_connect_connection_strings() {
        assert_eq!(
            connect_url("http://spark-connect-aster:15002"),
            "sc://spark-connect-aster:15002"
        );
        assert_eq!(
            connect_url("https://spark.example.com:443/"),
            "sc://spark.example.com:443/;use_ssl=true"
        );
        assert_eq!(connect_url("127.0.0.1:15002"), "sc://127.0.0.1:15002");
        assert_eq!(connect_url("sc://host:15002"), "sc://host:15002");
    }

    #[tokio::test]
    async fn spark_health_tracks_endpoint_reachability() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let engine = SparkEngine::new("spark-live", format!("http://{address}"), None);
        assert_eq!(engine.health().await, Health::Healthy);
        drop(listener);
        assert_eq!(engine.health().await, Health::Unavailable);
    }

    #[tokio::test]
    async fn a_spark_catalog_request_is_refused_before_connecting() {
        let engine = SparkEngine::new("spark-live", "http://spark.invalid:15002", None);
        let Err(error) = engine
            .execute(QueryRequest {
                sql: "select 1".into(),
                catalog: Some("hive".into()),
                schema: None,
                max_rows: None,
            })
            .await
        else {
            panic!("expected a refusal");
        };
        assert!(error.to_string().contains("no catalog switching"));
        assert!(engine.session.get().is_none());
    }

    #[tokio::test]
    async fn protected_trino_and_spark_refuse_without_backend_delegation() {
        let request = QueryRequest {
            sql: "SELECT 1".into(),
            catalog: None,
            schema: None,
            max_rows: None,
        };
        for engine in [
            engine_from_config(&engine_config("trino")).unwrap(),
            engine_from_config(&engine_config("spark")).unwrap(),
            engine_from_config(&engine_config("starrocks")).unwrap(),
        ] {
            assert!(matches!(
                engine
                    .execute_as_verified(request.clone(), &EngineIdentity::subject("alice"))
                    .await,
                Err(CoreError::Unauthorized(_))
            ));
        }
    }

    #[test]
    fn starrocks_sql_url_names_the_catalog_and_optional_database() {
        assert_eq!(
            starrocks_url("http://starrocks:8030/", "default_catalog", None).unwrap(),
            "http://starrocks:8030/api/v1/catalogs/default_catalog/sql"
        );
        assert_eq!(
            starrocks_url("http://starrocks:8030", "iceberg", Some("sales")).unwrap(),
            "http://starrocks:8030/api/v1/catalogs/iceberg/databases/sales/sql"
        );
        assert!(starrocks_url("http://starrocks:8030", "bad/name", None).is_err());
        assert!(starrocks_url("http://starrocks:8030", "default_catalog", Some("")).is_err());
    }

    #[test]
    fn starrocks_http_failures_preserve_analyzer_messages() {
        let error = starrocks_http_error(
            500,
            r#"{"status":"FAILED","code":"1","msg":"Column 'total_prices' cannot be resolved."}"#,
        );
        assert!(matches!(
            error,
            CoreError::Query(message) if message.contains("total_prices")
        ));
        let transport = starrocks_http_error(500, "<html>proxy failure</html>");
        assert!(matches!(transport, CoreError::Engine(_)));
    }

    #[test]
    fn starrocks_lines_scan_a_split_row_once() {
        let mut scanner = StarrocksLines::default();
        let mut seen = Vec::new();
        scanner
            .push(br#"{"data":["al"#, |line| {
                seen.push(line.to_string());
                Ok(())
            })
            .unwrap();
        // The buffered suffix was examined once and must not be rescanned.
        assert_eq!(scanner.scan_from, scanner.pending.len());
        scanner
            .push(b"pha\"]}\n", |line| {
                seen.push(line.to_string());
                Ok(())
            })
            .unwrap();
        assert_eq!(seen, vec![r#"{"data":["alpha"]}"#]);
        assert_eq!(scanner.scan_from, 0);
    }

    #[test]
    fn starrocks_ndjson_yields_columns_rows_and_failures() {
        let mut columns = Vec::new();
        let mut rows = Vec::new();
        let mut truncated = false;
        for line in [
            r#"{"connectionId":7}"#,
            r#"{"meta":[{"name":"id","type":"int(11)"},{"name":"label","type":"varchar"}]}"#,
            r#"{"data":[1,"alpha"]}"#,
            r#"{"data":[2,null]}"#,
            r#"{"statistics":{"returnRows":2}}"#,
        ] {
            apply_starrocks_line(line, &mut columns, &mut rows, 10, &mut truncated).unwrap();
        }
        assert_eq!(columns.len(), 2);
        assert_eq!(columns[0].name, "id");
        assert_eq!(columns[1].data_type, "varchar");
        assert_eq!(rows[1][1], serde_json::Value::Null);
        assert!(!truncated);

        let mut columns = Vec::new();
        let mut rows = Vec::new();
        let mut truncated = false;
        apply_starrocks_line(
            r#"{"data":[1]}"#,
            &mut columns,
            &mut rows,
            1,
            &mut truncated,
        )
        .unwrap();
        apply_starrocks_line(
            r#"{"data":[2]}"#,
            &mut columns,
            &mut rows,
            1,
            &mut truncated,
        )
        .unwrap();
        assert!(truncated);
        assert_eq!(rows.len(), 1);

        let error = apply_starrocks_line(
            r#"{"status":"FAILED","msg":"Access denied for table orders"}"#,
            &mut columns,
            &mut rows,
            10,
            &mut truncated,
        )
        .unwrap_err();
        assert!(matches!(error, CoreError::Query(message) if message.contains("Access denied")));
    }

    #[test]
    fn starrocks_endpoint_and_credential_are_not_leaked_in_debug() {
        let config = EngineConfig {
            id: "sr".into(),
            kind: "starrocks".into(),
            endpoint: "http://starrocks:8030".into(),
            routing_group: None,
            delegation: None,
            credential: Some(aster_core::EngineCredential {
                username: "root".into(),
                password: "s3cr3t".into(),
            }),
        };
        let printed = format!("{config:?}");
        assert!(!printed.contains("s3cr3t"), "{printed}");
        assert!(printed.contains("root"));
    }

    #[test]
    fn a_foreign_next_uri_is_rerouted_to_the_configured_endpoint() {
        let gateway = EngineInfo {
            id: EngineId::new("adhoc"),
            kind: "trino".into(),
            endpoint: "http://gateway:8080/".into(),
            routing_group: Some("lab".into()),
        };
        assert_eq!(
            engine_endpoint(
                &gateway,
                "http://trino.trino.svc:8080/v1/statement/queued/2026_1/abc/1?slug=x",
            ),
            "http://gateway:8080/v1/statement/queued/2026_1/abc/1?slug=x"
        );
        assert_eq!(
            engine_endpoint(&gateway, "/v1/statement/queued/2026_1/abc/1"),
            "http://gateway:8080/v1/statement/queued/2026_1/abc/1"
        );
    }

    #[test]
    fn a_statement_error_is_surfaced_and_a_transport_error_is_not() {
        // The server answered with a classified error: the statement is at fault,
        // so the caller sees the engine's own wording.
        let statement = spark_error(spark_connect::SparkError::value(
            "TABLE_OR_VIEW_NOT_FOUND",
            &[],
        ));
        assert!(matches!(statement, CoreError::Query(_)));

        // The gRPC layer never got an answer: a backend problem, kept generic.
        let transport = spark_error(spark_connect::SparkError::connect_msg("connection refused"));
        assert!(matches!(transport, CoreError::Engine(_)));
    }
}
