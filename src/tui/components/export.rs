use crate::parser::{Action, ResourceNode};
use crate::tui::app::BlastEntry;
use crate::tui::components::diff_lines;

pub fn impact_report(
    resource: &ResourceNode,
    upstream: &[BlastEntry],
    downstream: &[BlastEntry],
) -> String {
    let upstream = if upstream.is_empty() {
        "- None".to_owned()
    } else {
        upstream
            .iter()
            .map(|entry| format!("- {}", markdown_code(&entry.address)))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let downstream = downstream
        .iter()
        .filter(|entry| entry.depth > 0)
        .map(|entry| format!("- [ ] {}", markdown_code(&entry.address)))
        .collect::<Vec<_>>();
    let downstream = if downstream.is_empty() {
        "- No downstream dependents.".to_owned()
    } else {
        downstream.join("\n")
    };
    let diff = diff_lines(resource, false)
        .into_iter()
        .map(|line| line.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    let action_badge = match &resource.action {
        Action::Create => "+ Create",
        Action::Update => "~ Update",
        Action::Delete => "- Delete",
        Action::Replace => "-/+ Replace",
        Action::Read => "<- Read",
        Action::NoOp => "No-op",
    };

    format!(
        "# Terraform impact report\n\n\
         **Resource:** {}  \n\
         **Action:** `{}`\n\n\
         ## Diff summary\n\n\
         ```diff\n{}\n\
         ```\n\n\
         ## Upstream dependencies\n\n{}\n\n\
         ## Downstream blast radius\n\n{}\n",
        markdown_code(&resource.address),
        action_badge,
        diff,
        upstream,
        downstream
    )
}

fn markdown_code(value: &str) -> String {
    let longest_backticks = value
        .split(|character| character != '`')
        .map(str::len)
        .max()
        .unwrap_or(0);
    let fence = "`".repeat(longest_backticks + 1);
    format!("{fence}{value}{fence}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::Action;
    use serde_json::json;

    #[test]
    fn report_contains_upstream_and_checklist_and_always_redacts_secrets() {
        let resource = ResourceNode {
            address: "aws_db_instance.orders".to_owned(),
            resource_type: "aws_db_instance".to_owned(),
            name: "orders".to_owned(),
            provider: "test".to_owned(),
            action: Action::Update,
            before: json!({"password": "old-secret", "size": "small"}),
            after: json!({"password": "new-secret", "size": "large"}),
            before_sensitive: json!({"password": true}),
            after_sensitive: json!({"password": true}),
            depends_on: Vec::new(),
        };
        let upstream = vec![BlastEntry {
            address: "aws_subnet.private".to_owned(),
            depth: 1,
        }];
        let downstream = vec![
            BlastEntry {
                address: "aws_db_instance.orders".to_owned(),
                depth: 0,
            },
            BlastEntry {
                address: "aws_secretsmanager_secret.credentials".to_owned(),
                depth: 1,
            },
        ];

        let report = impact_report(&resource, &upstream, &downstream);
        assert!(report.contains("aws_db_instance.orders"));
        assert!(report.contains("~ Update"));
        assert!(report.contains("aws_subnet.private"));
        assert!(report.contains("- [ ] `aws_secretsmanager_secret.credentials`"));
        assert!(report.contains("[REDACTED]"));
        assert!(!report.contains("old-secret"));
        assert!(!report.contains("new-secret"));
    }
}
