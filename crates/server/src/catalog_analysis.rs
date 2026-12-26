//! Table facets resolve an exact, currently visible object on every request.
use crate::{catalog_inventory, AppState, QueryBody};
use aster_core::{authorize, Action, CatalogId, CoreError, EngineId, Principal, Result, TableRef};
use axum::http::HeaderMap;
use serde_json::{json, Value};

fn denied() -> CoreError {
    CoreError::Unauthorized("catalog entity is not available".into())
}

pub(crate) async fn contract(
    state: &AppState,
    principal: &Principal,
    id: &str,
    table: &TableRef,
    columns: &Value,
) -> Option<Value> {
    let bundle = state.compiled_contracts.as_ref()?;
    let mut candidates = bundle
        .physical_bindings
        .as_ref()?
        .bindings
        .iter()
        .filter(|binding| {
            binding.catalog == id
                && binding.namespace_segments == table.namespace_segments
                && binding.physical_name == table.name
        });
    let binding = candidates.next()?;
    if candidates.next().is_some() {
        return None;
    }
    let artifact = bundle
        .documents
        .iter()
        .find(|d| d.selection.path == binding.path)?;
    let selection = &artifact.selection;
    let context = crate::contract_reads::read_for_principal(
        state,
        principal,
        Some((&selection.path, &selection.sha256)),
    )
    .await
    .ok()?;
    let object = context["declared"].pointer(&binding.object)?;
    Some(json!({
        "id":selection.id, "version":selection.version, "path":selection.path,"sha256":selection.sha256,
        "object":object["name"], "pointer":binding.object, "admission":"admitted",
        "comparison":crate::contract_reads::compare(object, columns),
    }))
}

pub(crate) fn select_sql(
    quote: char,
    native: &str,
    table: &TableRef,
    columns: &[String],
    limit: u8,
) -> Option<String> {
    let identifier = |value: &str| {
        if value.is_empty() || value.chars().any(char::is_control) || value.contains('\\') {
            return None;
        }
        Some(format!(
            "{quote}{}{quote}",
            value.replace(quote, &format!("{quote}{quote}"))
        ))
    };
    let target = std::iter::once(native)
        .chain(table.namespace_segments.iter().map(String::as_str))
        .chain(std::iter::once(table.name.as_str()))
        .map(identifier)
        .collect::<Option<Vec<_>>>()?
        .join(".");
    let projection = if columns.is_empty() {
        "*".into()
    } else {
        columns
            .iter()
            .map(|name| identifier(name))
            .collect::<Option<Vec<_>>>()?
            .join(", ")
    };
    Some(format!("SELECT {projection} FROM {target} LIMIT {limit}"))
}

pub(crate) fn projection(contract: &Value) -> Vec<String> {
    contract["comparison"]["matched"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|field| field["observed"]["name"].as_str().map(str::to_owned))
        .collect()
}

pub(crate) fn preview_engine<'a>(
    state: &'a AppState,
    id: &str,
    table: &TableRef,
) -> Option<(
    &'a aster_core::CatalogBindingConfig,
    std::sync::Arc<dyn aster_core::QueryEngine>,
)> {
    let mut targets = state
        .config
        .catalog_bindings
        .iter()
        .filter(|b| b.catalog == id)
        .filter_map(|b| state.engines.get(&EngineId::new(&b.engine)).map(|e| (b, e)))
        .filter(|(b, e)| e.supports_preview(b.policy, table));
    let target = targets.next()?;
    targets.next().is_none().then_some(target)
}

pub(crate) async fn inspect(
    state: &AppState,
    principal: &Principal,
    headers: &HeaderMap,
    query: crate::CatalogDetailQuery,
) -> Result<Value> {
    authorize(principal, Action::ReadNotebook)?;
    let id = query.catalog.as_str();
    let namespace = &crate::web::decode_namespace(query.namespace.as_deref().ok_or_else(denied)?)?;
    let name = query.table.as_deref().ok_or_else(denied)?;
    let facet = query.facet.as_deref().unwrap_or_default();
    let expected_digest = query.expected_digest.as_deref();
    let unavailable = json!({"status":"unavailable"});
    crate::require_catalog_metadata(state, principal, id)?;
    let catalog = state.catalogs.get(&CatalogId::new(id)).ok_or_else(denied)?;
    let descriptor = catalog_inventory::tables(state, principal, headers, id, namespace)
        .await?
        .into_iter()
        .find(|entry| entry.table.name == name && entry.table.namespace_segments == *namespace)
        .ok_or_else(denied)?;
    let table = &descriptor.table;
    if facet == "lineage" {
        let allowed = catalog_inventory::namespaces(state, principal, headers, id).await?;
        if !allowed
            .iter()
            .any(|ns| ns.segments == table.namespace_segments)
        {
            return Err(denied());
        }
        let Some(graph) = catalog.table_lineage(table).await? else {
            return Ok(unavailable);
        };
        // A provider bot may see neighboring schemas that the caller cannot browse.
        let mut visible = std::collections::HashMap::new();
        let mut result =
            json!({"status":"available","source":catalog.kind(),"observedAt":crate::now()});
        for (key, nodes) in [
            ("upstream", graph.upstream),
            ("downstream", graph.downstream),
        ] {
            let mut peers = Vec::new();
            for node in nodes {
                let segments = node.namespace_segments;
                if !allowed.iter().any(|ns| ns.segments == segments) {
                    continue;
                }
                if !visible.contains_key(&segments) {
                    if visible.len() >= 16 {
                        return Ok(unavailable);
                    }
                    visible.insert(
                        segments.clone(),
                        catalog_inventory::tables(state, principal, headers, id, &segments).await?,
                    );
                }
                if visible[&segments]
                    .iter()
                    .any(|item| item.table.name == node.name)
                {
                    peers.push(json!({"namespaceSegments":segments,"namespace":crate::web::namespace_token(&segments)?,"table":node.name}));
                }
            }
            result[key] = json!(peers);
        }
        return Ok(result);
    }
    if facet != "preview" || !descriptor.schema_available || !catalog.authoritative_inventory() {
        return Ok(unavailable);
    }
    let (caller, verified, token) = crate::principal_with_session(state, headers)
        .await
        .map_err(|_| denied())?;
    if caller.subject != principal.subject {
        return Err(denied());
    }
    let Some((binding, engine)) = preview_engine(state, id, table) else {
        return Ok(unavailable);
    };
    let refreshed;
    let caller = if state.compiled_contracts.is_some() {
        refreshed = crate::current_identity::current_principal(state, headers, false)
            .await
            .map_err(|_| denied())?;
        &refreshed
    } else if expected_digest.is_none() && binding.policy == aster_core::BindingPolicy::Unprotected
    {
        // The only unprotected preview adapter supplies canned local rows.
        &caller
    } else {
        return Ok(unavailable);
    };
    let provider = crate::session_provider_token(state, headers).await;
    let schema = catalog.table_schema_as(table, provider.as_deref()).await?;
    if schema.table.name != name
        || schema.table.namespace_segments != *namespace
        || schema.columns.len() > 256
    {
        return Ok(unavailable);
    }
    let columns: Vec<String> = if state.compiled_contracts.is_some() {
        let Some(contract) = contract(state, caller, id, table, &json!(schema.columns)).await
        else {
            return Ok(unavailable);
        };
        if expected_digest.ok_or_else(denied)? != contract["sha256"] {
            return Err(denied());
        }
        projection(&contract)
    } else {
        schema
            .columns
            .into_iter()
            .map(|column| column.name)
            .collect()
    };
    if columns.is_empty() {
        return Ok(unavailable);
    }
    let sql = select_sql(
        engine.identifier_quote(),
        &binding.native_catalog,
        table,
        &columns,
        51,
    )
    .ok_or_else(denied)?;
    let body = QueryBody {
        sql,
        engine: Some(binding.engine.clone()),
        catalog_context: Some(id.into()),
        catalog: Some(binding.native_catalog.clone()),
        max_rows: Some(50),
        preview: true,
        ..Default::default()
    };
    let sample = crate::execute_query(state, caller, verified, token.as_ref(), &body)
        .await
        .map_err(|error| match error {
            CoreError::Unauthorized(_) => denied(),
            _ => CoreError::Engine("preview failed".into()),
        })?;
    if sample.columns.iter().map(|c| &c.name).ne(&columns)
        || sample.rows.len() > 50
        || sample.rows.iter().any(|row| row.len() != columns.len())
    {
        return Ok(unavailable);
    }
    Ok(
        json!({"status":"available","engine":binding.engine,"columns":sample.columns,"rows":sample.rows,"truncated":sample.truncated}),
    )
}
