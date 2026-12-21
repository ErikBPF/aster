//! Validate the complete deployment policy before accepting any requests.
use crate::{current_identity, odcs_intake};
use anyhow::{ensure, Context};
use aster_core::{AccessPolicy, AppConfig, BindingPolicy};
use std::{collections::HashSet, hash::Hash, path::Path, sync::Arc};

fn identifier(value: &str) -> bool {
    (1..=128).contains(&value.len())
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._:-".contains(&c))
}

fn unique<T: Eq + Hash>(values: &[T]) -> bool {
    values.iter().collect::<HashSet<_>>().len() == values.len()
}

pub(crate) fn parse(bytes: &[u8], pin: Option<&str>) -> anyhow::Result<AccessPolicy> {
    if let Some(expected) = pin {
        ensure!(
            odcs_intake::sha256(bytes) == expected,
            "access policy digest mismatch"
        );
    }
    let policy: AccessPolicy =
        serde_json::from_slice(bytes).map_err(|_| anyhow::anyhow!("invalid access policy JSON"))?;
    ensure!(
        policy.version == 1 && identifier(&policy.revision),
        "invalid access policy version or revision"
    );
    for (id, model) in &policy.models {
        let valid_token = model
            .token_env
            .strip_prefix("ASTER_AI_TOKEN_")
            .is_some_and(|suffix| {
                !suffix.is_empty()
                    && suffix
                        .bytes()
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_')
            });
        ensure!(
            aster_core::llm::valid_id(id)
                && identifier(&model.model.replace('/', "_"))
                && valid_token,
            "invalid access policy model"
        );
        let url = reqwest::Url::parse(&model.base_url).context("invalid access policy URL")?;
        let origin = url.origin().ascii_serialization();
        ensure!(
            url.scheme() == "https"
                && model.base_url.len() <= 2048
                && (model.base_url == origin || model.base_url == format!("{origin}/v1")),
            "invalid access policy destination"
        );
    }
    for (id, group) in &policy.groups {
        ensure!(
            current_identity::uuid(id).as_ref() == Some(id)
                && matches!(group.profile.as_str(), "user" | "admin"),
            "invalid access policy group"
        );
        ensure!(
            unique(&group.catalogs) && unique(&group.compute) && unique(&group.ai),
            "duplicate access policy grant"
        );
        ensure!(
            group.catalogs.iter().all(|c| identifier(c))
                && group
                    .compute
                    .iter()
                    .all(|g| group.catalogs.contains(&g.catalog) && identifier(&g.engine))
                && group.ai.iter().all(|g| policy.models.contains_key(&g.model)
                    && matches!(g.action.as_str(), "chat" | "generate_sql")),
            "invalid access policy grant"
        );
    }
    Ok(policy)
}

pub(crate) fn validate_inventory(policy: &AccessPolicy, config: &AppConfig) -> anyhow::Result<()> {
    for group in policy.groups.values() {
        ensure!(
            group
                .catalogs
                .iter()
                .all(|id| config.catalogs.iter().any(|c| &c.id == id)),
            "access policy references unknown catalog"
        );
        for pair in &group.compute {
            ensure!(
                config
                    .catalog_bindings
                    .iter()
                    .any(|b| b.catalog == pair.catalog
                        && b.engine == pair.engine
                        && b.policy == BindingPolicy::Protected)
                    && config.engines.iter().any(|e| e.id == pair.engine
                        && e.kind == "trino"
                        && e.delegation.is_some()),
                "access policy requires a protected delegated Trino binding"
            );
        }
    }
    Ok(())
}

pub(crate) async fn load(config: &AppConfig) -> anyhow::Result<Option<Arc<AccessPolicy>>> {
    let pin = std::env::var_os("ASTER_ACCESS_POLICY_SHA256");
    let Some(path) = std::env::var_os("ASTER_ACCESS_POLICY_FILE") else {
        ensure!(pin.is_none(), "access policy file required with digest");
        return Ok(None);
    };
    let policy = tokio::task::spawn_blocking(move || {
        let bytes = odcs_intake::read_regular(Path::new(&path), 1 << 20)
            .context("cannot read access policy")?;
        parse(&bytes, pin.as_ref().map(|s| s.to_str().unwrap_or_default()))
    })
    .await??;
    validate_inventory(&policy, config)?;
    Ok(Some(Arc::new(policy)))
}
