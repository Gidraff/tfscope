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
    pub drifted: bool,
}

/// Auto-detects whether the JSON input is a `terraform show -json` plan or a `.tfstate` file.
pub fn parse_terraform_json(raw: &str) -> Result<Vec<ResourceNode>> {
    if raw.trim().is_empty() {
        return Err(eyre!(
            "No JSON data received from stdin or the input file (input is empty or whitespace-only). If piped, check the producing command's stderr."
        ));
    }

    let root: Value = serde_json::from_str(raw)?;

    if root.get("backend").is_some()
        && !root
            .get("resources")
            .is_some_and(serde_json::Value::is_array)
    {
        return Err(eyre!(
            "This is a Terraform backend pointer file, not state data. Run `terraform state pull | tfscope` to load the actual state."
        ));
    }

    if root.get("resource_changes").is_some()
        || root.get("resource_drift").is_some()
        || root.get("planned_values").is_some()
    {
        plan::parse_plan(&root)
    } else if root.get("resources").is_some() {
        state::parse_state(&root)
    } else {
        Err(eyre!(
            "Unrecognized JSON format: expected Terraform/OpenTofu plan JSON or .tfstate"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::parse_terraform_json;

    #[test]
    fn empty_or_whitespace_input_reports_a_helpful_error() {
        for input in ["", " \n\t"] {
            let error = parse_terraform_json(input).unwrap_err();

            assert!(error.to_string().contains("No JSON data received"));
            assert!(error.to_string().contains("stdin or the input file"));
            assert!(error.to_string().contains("check the producing command"));
        }
    }

    #[test]
    fn backend_pointer_reports_how_to_pull_the_actual_state() {
        let input = r#"{"version": 3, "backend": {"type": "gcs", "config": {}}}"#;
        let error = parse_terraform_json(input).unwrap_err();

        assert!(error.to_string().contains("backend pointer file"));
        assert!(error.to_string().contains("terraform state pull | tfscope"));
    }

    #[test]
    fn resource_drift_only_plan_is_detected_and_parsed() {
        let input = r#"{
            "resource_drift": [{
                "address": "aws_instance.web",
                "type": "aws_instance",
                "name": "web",
                "provider_name": "registry.terraform.io/hashicorp/aws",
                "change": {"actions": ["update"]}
            }]
        }"#;

        let resources = parse_terraform_json(input).unwrap();

        assert_eq!(resources.len(), 1);
        assert!(resources[0].drifted);
    }
}
