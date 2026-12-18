use crate::parser::{Action, ResourceNode};
use crate::tui::components::redact_sensitive;
use ratatui::{
    style::{Color, Style},
    text::Line,
};
use serde_json::Value;
use similar::{ChangeTag, TextDiff};

pub fn diff_lines(resource: &ResourceNode, show_secrets: bool) -> Vec<Line<'static>> {
    if resource.action == Action::NoOp {
        let after = if show_secrets {
            resource.after.clone()
        } else {
            redact_sensitive(&resource.after, &resource.after_sensitive)
        };
        return pretty_json(&after)
            .lines()
            .map(|line| Line::from(line.to_owned()))
            .collect();
    }

    if resource.before == resource.after {
        return vec![Line::from("No attribute changes.")];
    }

    let (before, after) = if show_secrets {
        (resource.before.clone(), resource.after.clone())
    } else {
        let sensitivity = merge_sensitivity(&resource.before_sensitive, &resource.after_sensitive);
        (
            redact_sensitive(&resource.before, &sensitivity),
            redact_sensitive(&resource.after, &sensitivity),
        )
    };
    if before == after {
        return vec![Line::from("Sensitive values changed (redacted).")];
    }

    let before = pretty_json(&before);
    let after = pretty_json(&after);
    TextDiff::from_lines(&before, &after)
        .iter_all_changes()
        .map(|change| {
            let (prefix, style) = match change.tag() {
                ChangeTag::Delete => ("◀── ", Style::default().fg(Color::Red)),
                ChangeTag::Insert => ("──▶ ", Style::default().fg(Color::Green)),
                ChangeTag::Equal => ("  ", Style::default().fg(Color::DarkGray)),
            };
            Line::styled(format!("{prefix}{}", change.to_string().trim_end()), style)
        })
        .collect()
}

fn merge_sensitivity(before: &Value, after: &Value) -> Value {
    if before == &Value::Bool(true) || after == &Value::Bool(true) {
        return Value::Bool(true);
    }

    match (before, after) {
        (Value::Object(before), Value::Object(after)) => {
            let mut merged = before.clone();
            for (key, after_mask) in after {
                let before_mask = before.get(key).unwrap_or(&Value::Null);
                merged.insert(key.clone(), merge_sensitivity(before_mask, after_mask));
            }
            Value::Object(merged)
        }
        (Value::Array(before), Value::Array(after)) => {
            let length = before.len().max(after.len());
            Value::Array(
                (0..length)
                    .map(|index| {
                        let before_mask = before.get(index).unwrap_or(&Value::Null);
                        let after_mask = after.get(index).unwrap_or(&Value::Null);
                        merge_sensitivity(before_mask, after_mask)
                    })
                    .collect(),
            )
        }
        (Value::Object(_), _) => before.clone(),
        (_, Value::Object(_)) => after.clone(),
        (Value::Array(_), _) => before.clone(),
        (_, Value::Array(_)) => after.clone(),
        _ => Value::Null,
    }
}

fn pretty_json(value: &Value) -> String {
    serde_json::to_string_pretty(value).expect("serializing a JSON value should be infallible")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::Action;
    use serde_json::json;

    fn resource(
        before: Value,
        after: Value,
        before_sensitive: Value,
        after_sensitive: Value,
    ) -> ResourceNode {
        ResourceNode {
            address: "aws_db_instance.example".to_owned(),
            resource_type: "aws_db_instance".to_owned(),
            name: "example".to_owned(),
            provider: "test".to_owned(),
            action: Action::Update,
            before,
            after,
            before_sensitive,
            after_sensitive,
            depends_on: Vec::new(),
            drifted: false,
        }
    }

    #[test]
    fn renders_added_and_removed_lines_but_never_secret_values() {
        let resource = resource(
            json!({"password": "old-password", "size": 1}),
            json!({"password": "new-password", "size": 2}),
            json!({"password": true}),
            json!({"password": true}),
        );

        let rendered = diff_lines(&resource, false)
            .into_iter()
            .map(|line| line.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(rendered.contains("◀── "));
        assert!(rendered.contains("──▶ "));
        assert!(rendered.contains("[REDACTED]"));
        assert!(!rendered.contains("old-password"));
        assert!(!rendered.contains("new-password"));
    }

    #[test]
    fn unchanged_values_render_a_compact_message() {
        let resource = resource(
            json!({"size": 1}),
            json!({"size": 1}),
            Value::Null,
            Value::Null,
        );
        assert_eq!(
            diff_lines(&resource, false)[0].to_string(),
            "No attribute changes."
        );
    }

    #[test]
    fn sensitivity_in_either_version_redacts_both_sides() {
        let resource = resource(
            json!({"private_value": "old"}),
            json!({"private_value": "new"}),
            json!({"private_value": true}),
            Value::Null,
        );

        let rendered = diff_lines(&resource, false)
            .into_iter()
            .map(|line| line.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(rendered, "Sensitive values changed (redacted).");
        assert!(!rendered.contains("old"));
        assert!(!rendered.contains("new"));
    }

    #[test]
    fn reveal_mode_shows_sensitive_values() {
        let resource = resource(
            json!({"password": "old-password"}),
            json!({"password": "new-password"}),
            json!({"password": true}),
            json!({"password": true}),
        );
        let rendered = diff_lines(&resource, true)
            .into_iter()
            .map(|line| line.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(rendered.contains("old-password"));
        assert!(rendered.contains("new-password"));
    }

    #[test]
    fn no_op_resources_show_current_attributes_with_secrets_masked() {
        let mut resource = resource(
            json!({"config": {"password": "dont-show", "region": "west"}}),
            json!({"config": {"password": "dont-show", "region": "west"}}),
            json!({"config": {"password": true}}),
            json!({"config": {"password": true}}),
        );
        resource.action = Action::NoOp;

        let rendered = diff_lines(&resource, false)
            .into_iter()
            .map(|line| line.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(rendered.contains("west"));
        assert!(rendered.contains("[REDACTED]"));
        assert!(!rendered.contains("dont-show"));
    }
}
