pub mod plan;
pub mod state;

use color_eyre::{eyre::eyre, Result};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Create,
    Update,
    Delete,
    Replace,
    Read,
    NoOp,
}

impl Action {
    pub fn symbol(&self) -> &'static str {
        match self {
            Action::Create => "+",
            Action::Update => "~",
            Action::Delete => "-",
            Action::Replace => "-/+",
            Action::Read => "<-",
            Action::NoOp => " ",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ResourceNode {
    pub address: String,
    pub resource_type: String,
    pub name: String,
    pub provider: String,
    pub action: Action,
    pub before: Value,
    pub after: Value,
    pub before_sensitive: Value,
    pub after_sensitive: Value,
    pub depends_on: Vec<String>,
}

/// Auto-detects whether the JSON input is a `terraform show -json` plan or a `.tfstate` file.
pub fn parse_terraform_json(raw: &str) -> Result<Vec<ResourceNode>> {
    let root: Value = serde_json::from_str(raw)?;

    if root.get("resource_changes").is_some() || root.get("planned_values").is_some() {
        plan::parse_plan(&root)
    } else if root.get("resources").is_some() {
        state::parse_state(&root)
    } else {
        Err(eyre!(
            "Unrecognized JSON format: expected Terraform/OpenTofu plan JSON or .tfstate"
        ))
    }
}
