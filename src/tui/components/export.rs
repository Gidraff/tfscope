use crate::graph::SimulationResult;
use crate::parser::{Action, ResourceNode};
use crate::tui::app::BlastEntry;
use crate::tui::components::diff_lines;

pub fn impact_report(
    resource: &ResourceNode,
    upstream: &[BlastEntry],
    downstream: &[BlastEntry],
    simulation: Option<&SimulationResult>,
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
    let simulation = simulation
        .filter(|result| !result.root_taints.is_empty() || !result.cascaded.is_empty())
        .map(simulation_report)
        .unwrap_or_default();

    let mut report = format!(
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
    );
    if !simulation.is_empty() {
        report.push('\n');
        report.push_str(&simulation);
    }
    report
}

fn simulation_report(result: &SimulationResult) -> String {
    let mut roots: Vec<_> = result.root_taints.iter().collect();
    roots.sort();
    let roots = roots
        .into_iter()
        .map(|address| format!("- {} (`-/+`)", markdown_code(address)))
        .collect::<Vec<_>>()
        .join("\n");

    let mut cascaded: Vec<_> = result.cascaded.iter().collect();
    cascaded.sort();
    let cascaded = if cascaded.is_empty() {
        "- None".to_owned()
    } else {
        cascaded
            .into_iter()
            .map(|address| format!("- [ ] {} (`-/+`)", markdown_code(address)))
            .collect::<Vec<_>>()
            .join("\n")
    };

    format!(
        "## Simulated taint / replace impact\n\n\
         ### Tainted roots\n\n{roots}\n\n\
         ### Cascaded downstream replacements\n\n{cascaded}\n"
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

        let report = impact_report(&resource, &upstream, &downstream, None);
        assert!(report.contains("aws_db_instance.orders"));
        assert!(report.contains("~ Update"));
        assert!(report.contains("aws_subnet.private"));
        assert!(report.contains("- [ ] `aws_secretsmanager_secret.credentials`"));
        assert!(report.contains("[REDACTED]"));
        assert!(!report.contains("old-secret"));
        assert!(!report.contains("new-secret"));
    }

    #[test]
    fn report_includes_simulated_roots_and_cascaded_impact() {
        let resource = ResourceNode {
            address: "root".to_owned(),
            resource_type: "test_resource".to_owned(),
            name: "root".to_owned(),
            provider: "test".to_owned(),
            action: Action::NoOp,
            before: json!({}),
            after: json!({}),
            before_sensitive: json!({}),
            after_sensitive: json!({}),
            depends_on: Vec::new(),
        };
        let simulation = SimulationResult {
            root_taints: std::collections::HashSet::from(["root".to_owned()]),
            cascaded: std::collections::HashSet::from(["dependent".to_owned()]),
        };

        let report = impact_report(&resource, &[], &[], Some(&simulation));

        assert!(report.contains("## Simulated taint / replace impact"));
        assert!(report.contains("- `root` (`-/+`)"));
        assert!(report.contains("- [ ] `dependent` (`-/+`)"));
    }
}
