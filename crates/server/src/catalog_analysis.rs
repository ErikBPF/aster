//! Table facets resolve an exact, currently visible object on every request.
use crate::{catalog_inventory, AppState, QueryBody};
use aster_core::{
    authorize, Action, BindingPolicy, CatalogBindingConfig, CatalogId, CoreError, EngineId,
    Principal, Result, TableRef,
};
use axum::http::HeaderMap;
use serde_json::{json, Value};

fn denied() -> CoreError {
    CoreError::Unauthorized("catalog entity is not available".into())
}

pub(crate) async fn contract(
    state: &AppState,
    principal: &Principal,
    headers: &HeaderMap,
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
    let token = crate::session_provider_token(state, headers).await;
    let context = crate::contract_reads::read_as(
        state,
        principal,
        Some((&selection.path, &selection.sha256)),
        token.as_deref(),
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

fn preview_binding<'a>(
    bindings: &'a [CatalogBindingConfig],
    id: &str,
) -> Option<&'a CatalogBindingConfig> {
    let mut candidates = bindings.iter().filter(|binding| binding.catalog == id);
    let binding = candidates.next()?;
    let alias = bindings.iter().any(|other| {
        other.catalog != id
            && other.engine == binding.engine
            && other
                .native_catalog
                .eq_ignore_ascii_case(&binding.native_catalog)
    });
    (candidates.next().is_none() && !alias).then_some(binding)
}

pub(crate) fn preview_engine<'a>(
    state: &'a AppState,
    id: &str,
    descriptor: &aster_core::TableDescriptor,
) -> Option<(
    &'a CatalogBindingConfig,
    std::sync::Arc<dyn aster_core::QueryEngine>,
)> {
    let binding = preview_binding(&state.config.catalog_bindings, id)?;
    let engine = state.engines.get(&EngineId::new(&binding.engine))?;
    // Only the seeded fixture can use observed columns without a compiled contract.
    let simulation_fixture =
        binding.policy == BindingPolicy::Protected && state.compiled_contracts.is_none();
    if simulation_fixture
        && !(state.access.is_none()
            && crate::allow_protected_metadata()
            && std::env::var("ASTER_SIM_MODE").as_deref() == Ok("1")
            && id == "polaris"
            && binding.native_catalog == "polaris"
            && descriptor.table.namespace_segments == ["sales"]
            && descriptor.table.name == "orders")
    {
        return None;
    }
    engine
        .supports_preview(binding.policy, descriptor, simulation_fixture)
        .then_some((binding, engine))
}

// A declared mapping cannot make a missing or unobservable field visible.
async fn lineage_fields(
    catalog: &dyn aster_core::Catalog,
    table: &TableRef,
    token: Option<&str>,
) -> Result<std::collections::HashSet<String>> {
    let schema = catalog.table_schema_as(table, token).await?;
    if schema.table.name != table.name
        || schema.table.namespace_segments != table.namespace_segments
    {
        return Err(denied());
    }
    Ok(schema.columns.into_iter().map(|field| field.name).collect())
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
        if graph.declared {
            result["provenance"] = json!("declared");
        }
        let token = crate::session_provider_token(state, headers).await;
        let mut anchor_fields = None;
        let mut has_visible_edge = false;
        for (key, nodes) in [
            ("upstream", graph.upstream),
            ("downstream", graph.downstream),
        ] {
            let mut peers = Vec::new();
            for peer in nodes {
                let node = peer.table;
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
                let Some(neighbor) = visible[&segments].iter().find(|item| {
                    item.table.name == node.name && item.table.namespace_segments == segments
                }) else {
                    continue;
                };
                let mut columns = peer.columns;
                // Compiled inventory visibility alone does not grant field access.
                if state.compiled_contracts.is_some()
                    || !descriptor.schema_available
                    || !neighbor.schema_available
                {
                    columns.clear();
                } else if !columns.is_empty() {
                    if anchor_fields.is_none() {
                        anchor_fields =
                            Some(lineage_fields(catalog.as_ref(), table, token.as_deref()).await?);
                    }
                    let anchor = anchor_fields.as_ref().ok_or_else(denied)?;
                    let other =
                        lineage_fields(catalog.as_ref(), &neighbor.table, token.as_deref()).await?;
                    let (from, to) = if key == "upstream" {
                        (&other, anchor)
                    } else {
                        (anchor, &other)
                    };
                    columns.retain(|c| from.contains(&c.from) && to.contains(&c.to));
                }
                peers.push(json!({"namespaceSegments":segments,"namespace":crate::web::namespace_token(&segments)?,"table":node.name,"columns":columns}));
            }
            has_visible_edge |= !peers.is_empty();
            result[key] = json!(peers);
        }
        // An empty declaration would still reveal that a hidden relationship exists.
        if graph.declared && !has_visible_edge {
            return Ok(unavailable);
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
    let Some((binding, engine)) = preview_engine(state, id, &descriptor) else {
        return Ok(unavailable);
    };
    let refreshed;
    let caller = if state.compiled_contracts.is_some() {
        refreshed = crate::current_identity::current_principal(state, headers, false)
            .await
            .map_err(|_| denied())?;
        &refreshed
    } else if expected_digest.is_none() {
        // preview_engine allows only mock rows or the delegated simulation fixture here.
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
        let Some(contract) =
            contract(state, caller, headers, id, table, &json!(schema.columns)).await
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_binding_is_unambiguous() {
        let binding = CatalogBindingConfig {
            catalog: "lake".into(),
            engine: "starrocks".into(),
            native_catalog: "polaris".into(),
            policy: BindingPolicy::Protected,
        };
        let mut bindings = vec![binding.clone()];
        assert!(preview_binding(&bindings, "lake").is_some());
        bindings.push(CatalogBindingConfig {
            engine: "second".into(),
            ..binding.clone()
        });
        assert!(preview_binding(&bindings, "lake").is_none());
        bindings[1] = CatalogBindingConfig {
            catalog: "alias".into(),
            ..binding
        };
        assert!(preview_binding(&bindings, "lake").is_none());
    }
}
