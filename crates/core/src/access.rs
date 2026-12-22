//! A deployment policy grants complete operations to verified groups.
use crate::Principal;
use serde::{Deserialize, Deserializer};
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccessPolicy {
    pub version: u32,
    pub revision: String,
    #[serde(deserialize_with = "unique_keys")]
    pub groups: BTreeMap<String, GroupAccess>,
    #[serde(deserialize_with = "unique_keys")]
    pub models: BTreeMap<String, AccessModel>,
}

// Map deserialization otherwise silently overwrites an earlier grant.
fn unique_keys<'de, D: Deserializer<'de>, V: Deserialize<'de>>(
    deserializer: D,
) -> Result<BTreeMap<String, V>, D::Error> {
    struct Unique<V>(std::marker::PhantomData<V>);
    impl<'de, V: Deserialize<'de>> serde::de::Visitor<'de> for Unique<V> {
        type Value = BTreeMap<String, V>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("unique identifiers")
        }
        fn visit_map<M: serde::de::MapAccess<'de>>(
            self,
            mut map: M,
        ) -> Result<Self::Value, M::Error> {
            let mut result = BTreeMap::new();
            while let Some((key, value)) = map.next_entry()? {
                if result.insert(key, value).is_some() {
                    return Err(serde::de::Error::custom("duplicate identifier"));
                }
            }
            Ok(result)
        }
    }
    deserializer.deserialize_map(Unique(std::marker::PhantomData))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccessModel {
    pub model: String,
    pub base_url: String,
    pub token_env: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupAccess {
    pub profile: String,
    pub catalogs: Vec<String>,
    pub compute: Vec<ComputeGrant>,
    pub ai: Vec<AiGrant>,
}

#[derive(Deserialize, PartialEq, Eq, Hash)]
#[serde(deny_unknown_fields)]
pub struct ComputeGrant {
    pub catalog: String,
    pub engine: String,
}

#[derive(Deserialize, PartialEq, Eq, Hash)]
#[serde(deny_unknown_fields)]
pub struct AiGrant {
    pub model: String,
    pub action: String,
}

impl AccessPolicy {
    fn grants<'a>(&'a self, principal: &'a Principal) -> impl Iterator<Item = &'a GroupAccess> {
        principal.groups.iter().filter_map(|id| self.groups.get(id))
    }

    pub fn admin(&self, principal: &Principal) -> bool {
        self.grants(principal).any(|g| g.profile == "admin")
    }

    pub fn visible(&self, principal: &Principal, catalog: &str) -> bool {
        self.grants(principal)
            .any(|g| g.catalogs.iter().any(|c| c == catalog))
    }

    pub fn can_query(&self, principal: &Principal) -> bool {
        self.grants(principal).any(|g| !g.compute.is_empty())
    }

    pub fn compute(&self, principal: &Principal, catalog: &str, engine: &str) -> bool {
        self.grants(principal).any(|g| {
            g.catalogs.iter().any(|c| c == catalog)
                && g.compute
                    .iter()
                    .any(|pair| pair.catalog == catalog && pair.engine == engine)
        })
    }

    pub fn ai(&self, principal: &Principal, model: &str, action: &str) -> bool {
        self.grants(principal).any(|g| {
            g.ai.iter()
                .any(|pair| pair.model == model && pair.action == action)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Role;
    use serde_json::json;

    #[test]
    fn profiles_and_grants_do_not_form_cross_products() {
        let policy: AccessPolicy = serde_json::from_value(json!({
            "version":1,"revision":"r7","models":{},
            "groups":{
                "operators":{"profile":"admin","catalogs":[],"compute":[],"ai":[]},
                "sales":{"profile":"user","catalogs":["sales"],"compute":[{"catalog":"sales","engine":"east"}],"ai":[]},
                "research":{"profile":"user","catalogs":["research"],"compute":[{"catalog":"research","engine":"west"}],"ai":[]}
            }
        })).unwrap();
        let mut caller = Principal {
            subject: "ada".into(),
            roles: vec![Role::Admin],
            groups: vec!["operators".into()],
            user_uuid: None,
            display_name: None,
        };
        assert!(policy.admin(&caller));
        assert!(!policy.can_query(&caller));
        assert!(!policy.visible(&caller, "sales"));
        caller.groups.extend(["sales".into(), "research".into()]);
        assert!(policy.compute(&caller, "sales", "east"));
        assert!(policy.compute(&caller, "research", "west"));
        assert!(!policy.compute(&caller, "sales", "west"));
        assert!(!policy.compute(&caller, "research", "east"));
    }
}
