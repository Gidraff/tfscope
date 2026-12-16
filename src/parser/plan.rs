use super::{Action, ResourceNode};
use color_eyre::Result;
use serde::Deserialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

#[derive(Deserialize)]
struct RawPlan {
    #[serde(default)]
    resource_changes: Vec<RawResourceChange>,
    #[serde(default)]
    resource_drift: Vec<RawResourceChange>,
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
    let drift_addresses = raw
        .resource_drift
        .iter()
        .map(|resource| resource.address.clone())
        .collect::<HashSet<_>>();

    // Extract depends_on mappings recursively from configuration modules
    let mut deps_map: HashMap<String, Vec<String>> = HashMap::new();
    if let Some(config) = raw.configuration {
        if let Some(root_mod) = config.root_module {
            collect_deps(&root_mod, "", &mut deps_map);
        }
    }

    let mut parsed_addresses = HashSet::new();
    let mut nodes = raw
        .resource_changes
        .into_iter()
        .map(|resource| {
            parsed_addresses.insert(resource.address.clone());
            let drifted = drift_addresses.contains(&resource.address);
            into_resource_node(resource, &deps_map, drifted)
        })
        .collect::<Vec<_>>();

    nodes.extend(
        raw.resource_drift
            .into_iter()
            .filter(|resource| parsed_addresses.insert(resource.address.clone()))
            .map(|resource| into_resource_node(resource, &deps_map, true)),
    );

    Ok(nodes)
}

fn into_resource_node(
    resource: RawResourceChange,
    deps_map: &HashMap<String, Vec<String>>,
    drifted: bool,
) -> ResourceNode {
    let action = map_actions(&resource.change.actions);
    // Strip index suffix like "[0]" when looking up module-level config dependencies
    let base_addr = resource
        .address
        .split('[')
        .next()
        .unwrap_or(&resource.address);
    let depends_on = deps_map.get(base_addr).cloned().unwrap_or_default();

    ResourceNode {
        address: resource.address,
        resource_type: resource.resource_type,
        name: resource.name,
        provider: resource.provider_name,
        action,
        before: resource.change.before,
        after: resource.change.after,
        before_sensitive: resource.change.before_sensitive,
        after_sensitive: resource.change.after_sensitive,
        depends_on,
        drifted,
    }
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

#[cfg(test)]
mod tests {
    use super::parse_plan;
    use crate::parser::Action;
    use serde_json::json;

    #[test]
    fn parses_drift_only_resource_changes() {
        let plan = json!({
            "resource_drift": [{
                "address": "aws_instance.web",
                "type": "aws_instance",
                "name": "web",
                "provider_name": "registry.terraform.io/hashicorp/aws",
                "change": {
                    "actions": ["update"],
                    "before": {"instance_type": "t3.micro"},
                    "after": {"instance_type": "t3.small"}
                }
            }]
        });

        let resources = parse_plan(&plan).unwrap();

        assert_eq!(resources.len(), 1);
        assert_eq!(resources[0].address, "aws_instance.web");
        assert_eq!(resources[0].action, Action::Update);
        assert!(resources[0].drifted);
        assert_eq!(resources[0].before["instance_type"], "t3.micro");
        assert_eq!(resources[0].after["instance_type"], "t3.small");
    }

    #[test]
    fn merges_drift_metadata_into_matching_planned_resource() {
        let plan = json!({
            "resource_changes": [{
                "address": "aws_instance.web",
                "type": "aws_instance",
                "name": "web",
                "provider_name": "registry.terraform.io/hashicorp/aws",
                "change": {
                    "actions": ["no-op"],
                    "before": {"instance_type": "t3.micro"},
                    "after": {"instance_type": "t3.micro"}
                }
            }],
            "resource_drift": [{
                "address": "aws_instance.web",
                "type": "aws_instance",
                "name": "web",
                "provider_name": "registry.terraform.io/hashicorp/aws",
                "change": {
                    "actions": ["update"],
                    "before": {"instance_type": "t3.micro"},
                    "after": {"instance_type": "t3.small"}
                }
            }]
        });

        let resources = parse_plan(&plan).unwrap();

        assert_eq!(resources.len(), 1);
        assert_eq!(resources[0].action, Action::NoOp);
        assert!(resources[0].drifted);
        assert_eq!(resources[0].after["instance_type"], "t3.micro");
    }

    #[test]
    fn ordinary_plan_resources_are_not_drifted() {
        let plan = json!({
            "resource_changes": [{
                "address": "aws_instance.web",
                "type": "aws_instance",
                "name": "web",
                "provider_name": "registry.terraform.io/hashicorp/aws",
                "change": {"actions": ["update"]}
            }]
        });

        let resources = parse_plan(&plan).unwrap();

        assert_eq!(resources.len(), 1);
        assert!(!resources[0].drifted);
    }
}
