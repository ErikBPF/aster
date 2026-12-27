//! Same-catalog declarations from the operator of the ingestion job.
//! These describe transformations, not a historical record of query execution.
use aster_core::catalog::{ColumnLineage, LineagePeer, TableLineage};
use aster_core::{CoreError, Result, TableRef};
use serde::Deserialize;
use std::collections::HashSet;

#[derive(Deserialize, PartialEq, Eq, Hash)]
#[serde(deny_unknown_fields)]
struct Endpoint {
    namespace: Vec<String>,
    table: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Edge {
    catalog: String,
    from: Endpoint,
    to: Endpoint,
    #[serde(default)]
    columns: Vec<ColumnLineage>,
}

pub(super) fn configured(id: &str) -> Result<Vec<Edge>> {
    let invalid = || CoreError::Invalid("invalid ASTER_POLARIS_LINEAGE".into());
    let raw = match std::env::var("ASTER_POLARIS_LINEAGE") {
        Err(std::env::VarError::NotPresent) => return Ok(Vec::new()),
        Ok(raw) if raw.len() <= 65536 => raw,
        _ => return Err(invalid()),
    };
    let mut edges: Vec<Edge> = serde_json::from_str(&raw).map_err(|_| invalid())?;
    edges.retain(|edge| edge.catalog == id);
    let mut seen = HashSet::new();
    let valid = |s: &str| !s.trim().is_empty() && !s.chars().any(char::is_control);
    for edge in &edges {
        if edge.from == edge.to
            || !seen.insert((&edge.from, &edge.to))
            || [&edge.from, &edge.to]
                .iter()
                .any(|t| t.namespace.len() != 1 || !valid(&t.namespace[0]) || !valid(&t.table))
            || edge
                .columns
                .iter()
                .any(|c| !valid(&c.from) || !valid(&c.to))
        {
            return Err(invalid());
        }
    }
    Ok(edges)
}

pub(super) fn direct(edges: &[Edge], table: &TableRef) -> Option<TableLineage> {
    let mut graph = TableLineage {
        declared: true,
        upstream: Vec::new(),
        downstream: Vec::new(),
    };
    let matches = |t: &Endpoint| t.namespace == table.namespace_segments && t.table == table.name;
    for edge in edges {
        let (peers, peer) = if matches(&edge.from) {
            (&mut graph.downstream, &edge.to)
        } else if matches(&edge.to) {
            (&mut graph.upstream, &edge.from)
        } else {
            continue;
        };
        peers.push(LineagePeer {
            table: TableRef {
                name: peer.table.clone(),
                namespace: peer.namespace[0].clone(),
                namespace_segments: peer.namespace.clone(),
            },
            columns: edge.columns.clone(),
        });
    }
    // Bound the number of peer schema lookups for a single inspection.
    (1..=16)
        .contains(&(graph.upstream.len() + graph.downstream.len()))
        .then_some(graph)
}
