//! Protected contract details follow caller browse. Legacy bundles use team grants.
use crate::{
    odcs_intake::{read_regular, CompiledBundle, MAX_CONFIG_BYTES},
    AppState,
};
use aster_core::{CatalogId, CoreError, Principal, Result};
use axum::http::HeaderMap;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Grants {
    format_version: u32,
    version: String,
    grants: Vec<Grant>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grant {
    path: String,
    sha256: String,
    teams: Vec<String>,
}

fn denied() -> CoreError {
    CoreError::Unauthorized("contract access denied".into())
}

pub(crate) async fn prepare(
    state: &AppState,
    headers: &HeaderMap,
    path: &str,
    digest: &str,
    object: &str,
) -> Result<Value> {
    prepare_inner(state, headers, path, digest, object, false).await
}

pub(crate) async fn prepare_for_ai(
    state: &AppState,
    headers: &HeaderMap,
    path: &str,
    digest: &str,
    object: &str,
) -> Result<Value> {
    prepare_inner(state, headers, path, digest, object, true).await
}

async fn prepare_inner(
    state: &AppState,
    headers: &HeaderMap,
    path: &str,
    digest: &str,
    object: &str,
    bounded: bool,
) -> Result<Value> {
    let principal = caller(state, headers).await?;
    let token = crate::session_provider_token(state, headers).await;
    let context = read_as(state, &principal, Some((path, digest)), token.as_deref()).await?;
    let index = object
        .strip_prefix("/schema/")
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|i| object == format!("/schema/{i}"))
        .ok_or_else(|| CoreError::Invalid("select an exact schema object pointer".into()))?;
    let declared = context["declared"]["schema"]
        .get(index)
        .ok_or_else(|| CoreError::Invalid("unknown schema object".into()))?;
    if bounded {
        crate::ai_context::validate(declared)?;
        crate::ai_context::validate(&context["declared"]["description"])?;
    }
    let bundle = state.compiled_contracts.as_ref().ok_or_else(denied)?;
    let candidates: Vec<_> = bundle
        .physical_bindings
        .iter()
        .flat_map(|c| c.bindings.iter().map(move |b| (c, b)))
        .filter(|(_, b)| b.path == path && b.object == object)
        .collect();
    let mut binding = json!({"status":"missing"});
    let observation = match candidates.as_slice() {
        [] => json!({"status":"unavailable"}),
        [(config, physical)] => {
            binding = json!({"status":"resolved","version":config.version,"catalog":physical.catalog,
                "namespaceSegments":physical.namespace_segments,"physicalName":physical.physical_name});
            if crate::require_catalog_metadata(state, &principal, &physical.catalog).is_err() {
                if state.access.is_some() {
                    binding = json!({"status":"missing"});
                }
                json!({"status":"denied"})
            } else if let Some(catalog) = state
                .catalogs
                .get(&aster_core::CatalogId::new(&physical.catalog))
            {
                let table = aster_core::TableRef {
                    namespace: physical.namespace_segments.join("."),
                    namespace_segments: physical.namespace_segments.clone(),
                    name: physical.physical_name.clone(),
                };
                let observed = if bounded {
                    tokio::time::timeout(
                        std::time::Duration::from_secs(1),
                        catalog.table_schema_bounded(&table, 256 * 1024, 2),
                    )
                    .await
                    .unwrap_or_else(|_| Err(CoreError::Catalog("observation deadline".into())))
                } else {
                    catalog.table_schema_as(&table, token.as_deref()).await
                };
                match observed {
                    Ok(schema)
                        if schema.table.namespace_segments == table.namespace_segments
                            && schema.table.name == table.name
                            && (!bounded
                                || (schema.columns.len() <= 64
                                    && crate::ai_context::serialize(&schema, 4096).is_ok())) =>
                    {
                        json!({"status":"observed","catalog":physical.catalog,"observedAt":crate::now(),"schema":schema})
                    }
                    Ok(_) => json!({"status":"unavailable"}),
                    Err(error) => {
                        tracing::warn!(%error, "contract observation unavailable");
                        json!({"status":"unavailable"})
                    }
                }
            } else {
                json!({"status":"unavailable"})
            }
        }
        _ => {
            binding = json!({"status":"ambiguous"});
            json!({"status":"unavailable"})
        }
    };
    let comparison = if !bounded && observation["status"] == "observed" {
        compare(declared, &observation["schema"]["columns"])
    } else {
        json!({"status":"unknown"})
    };
    Ok(
        json!({"declared":declared,"contractMeaning":context["declared"]["description"],"provenance":context["provenance"],
        "object":object,"binding":binding,"observation":observation,"comparison":comparison}),
    )
}

pub(crate) fn compare(declared: &Value, observed: &Value) -> Value {
    if !observed.is_array() {
        return json!({"status":"unknown"});
    }
    let fields = declared["properties"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let columns = observed.as_array().cloned().unwrap_or_default();
    let physical = |field: &Value| field["physicalName"].as_str().map(str::to_owned);
    json!({"status":"separate_facts",
            "declaredOnly":fields.iter().filter(|f| physical(f).is_some_and(|name| !columns.iter().any(|c| c["name"] == name))).collect::<Vec<_>>(),
            "unmappedDeclared":fields.iter().filter(|f| physical(f).is_none()).collect::<Vec<_>>(),
            "observedOnly":columns.iter().filter(|c| !fields.iter().any(|f| physical(f).is_some_and(|name| c["name"] == name))).map(|c| &c["name"]).collect::<Vec<_>>(),
            "matched":fields.iter().filter_map(|f| physical(f).and_then(|name| columns.iter().find(|c| c["name"] == name).map(|c| json!({"declared":f,"observed":c,"mapping":"declared physicalName"})))).collect::<Vec<_>>()})
}

fn grants(bundle: &CompiledBundle) -> Result<Grants> {
    let path = bundle.root.join("grants.json");
    if !path.exists() {
        return Ok(Grants {
            format_version: 1,
            version: "absent".into(),
            grants: vec![],
        });
    }
    let bytes = read_regular(&path, MAX_CONFIG_BYTES)?;
    let grants: Grants = serde_json::from_slice(&bytes).map_err(|_| denied())?;
    let mut seen = std::collections::HashSet::new();
    if grants.format_version != 1
        || grants.version.trim().is_empty()
        || grants.grants.iter().any(|g| {
            g.teams.is_empty()
                || g.teams.iter().any(|t| t.is_empty())
                || !seen.insert((&g.path, &g.sha256))
                || !bundle
                    .documents
                    .iter()
                    .any(|d| d.selection.path == g.path && d.selection.sha256 == g.sha256)
        })
    {
        return Err(denied());
    }
    Ok(grants)
}

pub(crate) async fn read(
    state: &AppState,
    headers: &HeaderMap,
    selection: Option<(&str, &str)>,
) -> Result<Value> {
    let principal = caller(state, headers).await?;
    let token = crate::session_provider_token(state, headers).await;
    read_as(state, &principal, selection, token.as_deref()).await
}

pub(crate) fn protected(state: &AppState, id: &str) -> bool {
    state
        .config
        .catalogs
        .iter()
        .any(|c| c.id == id && c.protected)
}

pub(crate) fn protected_bundle(state: &AppState) -> bool {
    state.compiled_contracts.as_ref().is_some_and(|bundle| {
        bundle
            .documents
            .iter()
            .all(|doc| protected(state, &doc.selection.target))
            && bundle
                .physical_bindings
                .iter()
                .flat_map(|config| &config.bindings)
                .all(|binding| protected(state, &binding.catalog))
    })
}

pub(crate) async fn caller(state: &AppState, headers: &HeaderMap) -> Result<Principal> {
    if state.current_identity.is_none() && protected_bundle(state) {
        let (principal, verified, token) = crate::principal_with_session(state, headers)
            .await
            .map_err(|_| denied())?;
        if verified && token.is_some() {
            return Ok(principal);
        }
        return Err(denied());
    }
    crate::current_identity::current_principal(state, headers, false)
        .await
        .map_err(|_| denied())
}

async fn legacy_grants(state: &AppState) -> Result<Grants> {
    if protected_bundle(state) {
        return Ok(Grants {
            format_version: 1,
            version: "polaris".into(),
            grants: vec![],
        });
    }
    let bundle = state.compiled_contracts.as_ref().ok_or_else(denied)?;
    let input = bundle.clone();
    // Re-read grants on every request, including cached documents.
    let grants = tokio::task::spawn_blocking(move || grants(&input))
        .await
        .map_err(|_| denied())?
        .map_err(|_| denied())?;
    if grants.grants.iter().flat_map(|g| &g.teams).any(|team| {
        if let Some(teams) = &state.team_git_targets {
            !teams.contains_team(team)
        } else {
            !state
                .team_workspaces
                .as_ref()
                .is_some_and(|teams| teams.contains_team(team))
        }
    }) {
        return Err(denied());
    }
    Ok(grants)
}

// Request-local only. One caller lookup per catalog and namespace, including failures.
type Listings = HashMap<(String, Vec<String>), HashSet<String>>;

async fn visible_objects(
    state: &AppState,
    principal: &Principal,
    token: Option<&str>,
    document: &crate::odcs_intake::Selection,
    listings: &mut Listings,
) -> Result<Option<usize>> {
    let bundle = state.compiled_contracts.as_ref().ok_or_else(denied)?;
    let bindings = bundle
        .physical_bindings
        .iter()
        .flat_map(|config| &config.bindings)
        .filter(|b| b.path == document.path);
    if !protected(state, &document.target)
        && !bindings.clone().any(|b| protected(state, &b.catalog))
    {
        return Ok(None);
    }
    // A binding in another catalog cannot authorize this protected artifact.
    if bindings.clone().any(|b| b.catalog != document.target) {
        return Ok(Some(0));
    }
    let Some(token) = token.filter(|s| !s.is_empty()) else {
        return Ok(Some(0));
    };
    let mut count = 0;
    for binding in bindings {
        if !protected(state, &binding.catalog)
            || !crate::catalog_metadata_visible(state, principal, &binding.catalog)
        {
            continue;
        }
        let key = (binding.catalog.clone(), binding.namespace_segments.clone());
        if !listings.contains_key(&key) {
            if listings.len() >= 128 {
                return Err(denied());
            }
            let catalog = state
                .catalogs
                .get(&CatalogId::new(&binding.catalog))
                .ok_or_else(denied)?;
            let descriptors = catalog
                .list_descriptors_qualified_as(&binding.namespace_segments, Some(token))
                .await
                .unwrap_or_default();
            let mut names = HashSet::new();
            if descriptors.len() > 4096
                || descriptors.into_iter().any(|d| {
                    d.table.namespace_segments != binding.namespace_segments
                        || d.table.name.is_empty()
                        || !names.insert(d.table.name)
                })
            {
                return Err(denied());
            }
            listings.insert(key.clone(), names);
        }
        if listings[&key].contains(&binding.physical_name) {
            count += 1;
        }
    }
    Ok(Some(count))
}

/// Legacy callers have no bearer token and cannot access protected mappings.
pub(crate) async fn read_for_principal(
    state: &AppState,
    principal: &Principal,
    selection: Option<(&str, &str)>,
) -> Result<Value> {
    read_as(state, principal, selection, None).await
}

pub(crate) async fn read_as(
    state: &AppState,
    principal: &Principal,
    selection: Option<(&str, &str)>,
    token: Option<&str>,
) -> Result<Value> {
    tokio::time::timeout(
        std::time::Duration::from_secs(10),
        project(state, principal, selection, token, true),
    )
    .await
    .map_err(|_| denied())?
}

pub(crate) async fn inventory_contracts(
    state: &AppState,
    principal: &Principal,
    token: Option<&str>,
) -> Result<Value> {
    tokio::time::timeout(
        std::time::Duration::from_secs(10),
        project(state, principal, None, token, false),
    )
    .await
    .map_err(|_| denied())?
}

async fn project(
    state: &AppState,
    principal: &Principal,
    selection: Option<(&str, &str)>,
    token: Option<&str>,
    include_headers: bool,
) -> Result<Value> {
    let bundle = state.compiled_contracts.as_ref().ok_or_else(denied)?;
    let grants = legacy_grants(state).await?;
    let admitted = |path: &str, digest: &str| {
        grants.grants.iter().any(|g| {
            g.path == path
                && g.sha256 == digest
                && g.teams.iter().any(|team| {
                    if let Some(teams) = &state.team_git_targets {
                        teams.member(team, principal).is_ok()
                    } else {
                        state
                            .team_workspaces
                            .as_ref()
                            .is_some_and(|teams| teams.member(team, principal).is_ok())
                    }
                })
        })
    };
    let mut contracts = Vec::new();
    let mut listings = Listings::new();
    for artifact in &bundle.documents {
        let doc = &artifact.selection;
        if selection.is_some_and(|(path, digest)| path != doc.path || digest != doc.sha256) {
            continue;
        }
        let visible = visible_objects(state, principal, token, doc, &mut listings).await?;
        match visible {
            Some(0) => continue,
            None if !admitted(&doc.path, &doc.sha256) => continue,
            _ => {}
        }
        if selection.is_some() {
            let mut provenance = json!({"bundle":bundle.bundle,"version":bundle.version,"manifestSha256":bundle.manifest_sha256,
                "path":doc.path,"sha256":doc.sha256,"target":doc.target});
            if visible.is_none() {
                provenance["grantsVersion"] = json!(grants.version);
            }
            return detail(artifact, provenance, visible);
        }
        if include_headers
            || visible.is_none_or(|count| count == artifact.document.projection.schema.len())
        {
            contracts.push(json!({"path":doc.path,"sha256":doc.sha256,"id":doc.id,"version":doc.version,"target":doc.target}));
        }
    }
    if selection.is_some() {
        return Err(denied());
    }
    Ok(json!({"contracts":contracts}))
}

fn detail(
    artifact: &crate::odcs_intake::CompiledArtifact,
    provenance: Value,
    visible: Option<usize>,
) -> Result<Value> {
    if let Some(count) = visible {
        if count == 0 {
            return Err(denied());
        }
        if count != artifact.document.projection.schema.len() {
            return Ok(
                json!({"declared":{"id":artifact.selection.id,"version":artifact.selection.version},"provenance":provenance}),
            );
        }
    }
    let original_source = std::str::from_utf8(&artifact.document.source)
        .map_err(|_| CoreError::Invalid("ODCS input is not UTF-8".into()))?;
    Ok(
        json!({"declared":artifact.document.raw,"originalSource":original_source,"provenance":provenance}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protected_projection_hides_unlisted_objects() {
        let source = json!({"apiVersion":"v3.2.0","kind":"DataContract","id":"sales","version":"1.0.0","status":"draft",
            "schema":[{"name":"orders","properties":[]},{"name":"customer","properties":[]}]}).to_string();
        let artifact = crate::odcs_intake::CompiledArtifact {
            selection: serde_json::from_value(json!({"path":"compiled/sales.yaml","target":"polaris","sha256":"pin","id":"sales","version":"1.0.0"})).unwrap(),
            document: aster_core::odcs::OdcsDocument::parse(source.as_bytes()).unwrap()
        };
        assert_eq!(
            detail(&artifact, json!({}), Some(1)).unwrap(),
            json!({"declared":{"id":"sales","version":"1.0.0"},"provenance":{}})
        );
        assert!(detail(&artifact, json!({}), Some(0)).is_err());
        assert_eq!(
            detail(&artifact, json!({}), Some(2)).unwrap()["originalSource"],
            source
        );
    }
}
