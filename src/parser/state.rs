use super::{Action, ResourceNode};
use color_eyre::Result;
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
struct RawState {
    #[serde(default)]
    resources: Vec<RawStateResource>,
}

#[derive(Deserialize)]
struct RawStateResource {
    #[serde(default)]
    module: Option<String>,
    #[serde(rename = "type")]
    resource_type: String,
    name: String,
    provider: String,
    #[serde(default)]
    instances: Vec<RawInstance>,
}

#[derive(Deserialize)]
struct RawInstance {
    #[serde(default)]
    index_key: Option<Value>,
    #[serde(default)]
    attributes: Value,
    #[serde(default)]
    dependencies: Vec<String>,
}

pub fn parse_state(root: &Value) -> Result<Vec<ResourceNode>> {
    let raw: RawState = serde_json::from_value(root.clone())?;
    let mut nodes = Vec::new();

    for res in raw.resources {
        let base_addr = match &res.module {
            Some(m) if !m.is_empty() => format!("{}.{}.{}", m, res.resource_type, res.name),
            _ => format!("{}.{}", res.resource_type, res.name),
        };

        for inst in res.instances {
            let address = match &inst.index_key {
                Some(Value::Number(n)) => format!("{}[{}]", base_addr, n),
                Some(Value::String(s)) => format!("{}[\"{}\"]", base_addr, s),
                _ => base_addr.clone(),
            };

            nodes.push(ResourceNode {
                address,
                resource_type: res.resource_type.clone(),
                name: res.name.clone(),
                provider: res.provider.clone(),
                action: Action::NoOp,
                before: inst.attributes.clone(),
                after: inst.attributes,
                before_sensitive: Value::Null,
                after_sensitive: Value::Null,
                depends_on: inst.dependencies,
                drifted: false,
            });
        }
    }

    Ok(nodes)
}
