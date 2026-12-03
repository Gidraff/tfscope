use super::{Action, ResourceNode};
use color_eyre::Result;
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;

#[derive(Deserialize)]
struct RawPlan {
    #[serde(default)]
    resource_changes: Vec<RawResourceChange>,
    configuration: Option<RawConfiguration>,
}

#[derive(Deserialize)]
struct RawResourceChange {
    address: String,
    #[serde(rename = "type")]
    resource_type: String,
    name: String,
    provider_name: String,
    change: RawChange,
}

#[derive(Deserialize)]
struct RawChange {
    actions: Vec<String>,
    #[serde(default)]
    before: Value,
    #[serde(default)]
    after: Value,
    #[serde(default)]
    before_sensitive: Value,
    #[serde(default)]
    after_sensitive: Value,
}

#[derive(Deserialize)]
struct RawConfiguration {
    root_module: Option<RawModule>,
}

#[derive(Deserialize)]
struct RawModule {
    #[serde(default)]
    resources: Vec<RawConfigResource>,
    #[serde(default)]
    module_calls: HashMap<String, RawModuleCall>,
}

#[derive(Deserialize)]
struct RawModuleCall {
    module: Option<RawModule>,
}

#[derive(Deserialize)]
struct RawConfigResource {
    address: String,
    #[serde(default)]
    depends_on: Vec<String>,
}

pub fn parse_plan(root: &Value) -> Result<Vec<ResourceNode>> {
    let raw: RawPlan = serde_json::from_value(root.clone())?;

    // Extract depends_on mappings recursively from configuration modules
    let mut deps_map: HashMap<String, Vec<String>> = HashMap::new();
    if let Some(config) = raw.configuration {
        if let Some(root_mod) = config.root_module {
            collect_deps(&root_mod, "", &mut deps_map);
        }
    }

    let nodes = raw
        .resource_changes
        .into_iter()
        .map(|rc| {
            let action = map_actions(&rc.change.actions);
            // Strip index suffix like "[0]" when looking up module-level config dependencies
            let base_addr = rc.address.split('[').next().unwrap_or(&rc.address);
            let depends_on = deps_map.get(base_addr).cloned().unwrap_or_default();

            ResourceNode {
                address: rc.address,
                resource_type: rc.resource_type,
                name: rc.name,
                provider: rc.provider_name,
                action,
                before: rc.change.before,
                after: rc.change.after,
                before_sensitive: rc.change.before_sensitive,
                after_sensitive: rc.change.after_sensitive,
                depends_on,
            }
        })
        .collect();

    Ok(nodes)
}

fn collect_deps(module: &RawModule, prefix: &str, out: &mut HashMap<String, Vec<String>>) {
    for res in &module.resources {
        let full_addr = if prefix.is_empty() {
            res.address.clone()
        } else {
            format!("{}.{}", prefix, res.address)
        };
        let scoped_deps = res
            .depends_on
            .iter()
            .map(|d| {
                if prefix.is_empty() {
                    d.clone()
                } else {
                    format!("{}.{}", prefix, d)
                }
            })
            .collect();
        out.insert(full_addr, scoped_deps);
    }

    for (mod_name, call) in &module.module_calls {
        if let Some(sub_mod) = &call.module {
            let next_prefix = if prefix.is_empty() {
                format!("module.{}", mod_name)
            } else {
                format!("{}.module.{}", prefix, mod_name)
            };
            collect_deps(sub_mod, &next_prefix, out);
        }
    }
}

fn map_actions(actions: &[String]) -> Action {
    match actions
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["create"] => Action::Create,
        ["update"] => Action::Update,
        ["delete"] => Action::Delete,
        ["delete", "create"] | ["create", "delete"] => Action::Replace,
        ["read"] => Action::Read,
        _ => Action::NoOp,
    }
}
