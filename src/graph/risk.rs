use crate::parser::{Action, ResourceNode};
use serde_json::Value;

const HIGH_RISK_THRESHOLD: u8 = 4;
const CRITICAL_RESOURCE_BONUS: u8 = 3;
const SECURITY_SENSITIVE_BONUS: u8 = 3;
const LARGE_BLAST_RADIUS_BONUS: u8 = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RiskAssessment {
    pub score: u8,
    pub reasons: Vec<String>,
    pub downstream_count: usize,
}

pub(super) fn score_resource(resource: &ResourceNode, downstream_count: usize) -> u8 {
    risk_factors(resource, downstream_count).map_or(0, RiskFactors::score)
}

pub(super) fn assess_resource(resource: &ResourceNode, downstream_count: usize) -> RiskAssessment {
    let factors = risk_factors(resource, downstream_count);
    let score = factors.map_or(0, RiskFactors::score);
    let mut reasons = Vec::new();
    if let Some(action_reason) = action_reason(&resource.action) {
        reasons.push(action_reason.to_owned());
    }
    if let Some(factors) = factors {
        if factors.critical_resource {
            reasons.push("critical resource type".to_owned());
        }
        if factors.iam_policy {
            reasons.push("IAM policy change".to_owned());
        }
        if factors.open_ingress {
            reasons.push("open ingress from 0.0.0.0/0".to_owned());
        }
        if factors.large_blast_radius {
            reasons.push(format!(
                "large blast radius ({} downstream dependents)",
                downstream_count
            ));
        }
    }
    RiskAssessment {
        score,
        reasons,
        downstream_count,
    }
}

#[derive(Clone, Copy)]
struct RiskFactors {
    action_score: u8,
    critical_resource: bool,
    iam_policy: bool,
    open_ingress: bool,
    large_blast_radius: bool,
}

impl RiskFactors {
    fn score(self) -> u8 {
        self.action_score
            .saturating_add(u8::from(self.critical_resource) * CRITICAL_RESOURCE_BONUS)
            .saturating_add(u8::from(self.iam_policy) * SECURITY_SENSITIVE_BONUS)
            .saturating_add(u8::from(self.open_ingress) * SECURITY_SENSITIVE_BONUS)
            .saturating_add(u8::from(self.large_blast_radius) * LARGE_BLAST_RADIUS_BONUS)
    }
}

fn risk_factors(resource: &ResourceNode, downstream_count: usize) -> Option<RiskFactors> {
    let action_score = match &resource.action {
        Action::Create | Action::Update => 1,
        Action::Delete | Action::Replace => 2,
        Action::Read | Action::NoOp => return None,
    };
    let resource_type = resource.resource_type.to_ascii_lowercase();
    let critical_resource = [
        "_db_instance",
        "_rds_cluster",
        "_kms_key",
        "_vpc",
        "_eks_cluster",
        "_s3_bucket",
    ]
    .iter()
    .any(|suffix| resource_type.ends_with(suffix));
    let iam_policy = resource_type.contains("iam") && resource_type.contains("policy");
    let open_ingress =
        is_security_group(&resource_type) && contains_open_ingress(&resource_type, &resource.after);
    Some(RiskFactors {
        action_score,
        critical_resource,
        iam_policy,
        open_ingress,
        large_blast_radius: downstream_count >= 3,
    })
}

fn action_reason(action: &Action) -> Option<&'static str> {
    match action {
        Action::Create => Some("create action"),
        Action::Update => Some("update action"),
        Action::Delete => Some("destroy action"),
        Action::Replace => Some("replacement action"),
        Action::Read | Action::NoOp => None,
    }
}

pub(crate) fn is_high_risk(score: u8) -> bool {
    score >= HIGH_RISK_THRESHOLD
}

fn is_security_group(resource_type: &str) -> bool {
    resource_type.contains("security_group") || resource_type.contains("securitygroup")
}

fn contains_open_ingress(resource_type: &str, value: &Value) -> bool {
    if resource_type.contains("ingress") {
        return contains_open_cidr(value);
    }

    match value {
        Value::Array(values) => values
            .iter()
            .any(|value| contains_open_ingress(resource_type, value)),
        Value::Object(object) => {
            if object.get("type").and_then(Value::as_str) == Some("ingress")
                && contains_open_cidr(value)
            {
                return true;
            }
            object.iter().any(|(key, value)| {
                if key == "ingress" && contains_open_cidr(value) {
                    true
                } else {
                    contains_open_ingress(resource_type, value)
                }
            })
        }
        _ => false,
    }
}

fn contains_open_cidr(value: &Value) -> bool {
    match value {
        Value::String(value) => value == "0.0.0.0/0",
        Value::Array(values) => values.iter().any(contains_open_cidr),
        Value::Object(object) => object.values().any(contains_open_cidr),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{is_high_risk, score_resource};
    use crate::parser::{Action, ResourceNode};
    use serde_json::{json, Value};

    fn resource(resource_type: &str, action: Action, before: Value, after: Value) -> ResourceNode {
        ResourceNode {
            address: format!("{resource_type}.test"),
            resource_type: resource_type.to_owned(),
            name: "test".to_owned(),
            provider: "test".to_owned(),
            action,
            before,
            after,
            before_sensitive: Value::Null,
            after_sensitive: Value::Null,
            depends_on: Vec::new(),
            drifted: false,
        }
    }

    #[test]
    fn destructive_changes_with_three_dependents_are_high_risk() {
        let delete = resource("aws_instance", Action::Delete, Value::Null, Value::Null);
        let replace = resource("aws_instance", Action::Replace, Value::Null, Value::Null);

        assert_eq!(score_resource(&delete, 3), 4);
        assert_eq!(score_resource(&delete, 2), 2);
        assert_eq!(score_resource(&replace, 3), 4);
        assert!(is_high_risk(score_resource(&delete, 3)));
        assert!(!is_high_risk(score_resource(&delete, 2)));
    }

    #[test]
    fn critical_resource_types_are_high_risk_when_changed() {
        for resource_type in [
            "aws_db_instance",
            "aws_rds_cluster",
            "aws_kms_key",
            "aws_vpc",
            "aws_eks_cluster",
            "aws_s3_bucket",
        ] {
            let resource = resource(resource_type, Action::Update, Value::Null, Value::Null);
            assert!(
                is_high_risk(score_resource(&resource, 0)),
                "{resource_type} should be high risk"
            );
        }
    }

    #[test]
    fn iam_policies_and_open_ingress_changes_are_high_risk() {
        let policy = resource("aws_iam_policy", Action::Update, Value::Null, Value::Null);
        let open_ingress = resource(
            "aws_security_group",
            Action::Update,
            json!({"ingress": []}),
            json!({"ingress": [{"cidr_blocks": ["0.0.0.0/0"]}]}),
        );
        let standalone_ingress = resource(
            "aws_vpc_security_group_ingress_rule",
            Action::Update,
            Value::Null,
            json!({"cidr_ipv4": "0.0.0.0/0"}),
        );

        assert!(is_high_risk(score_resource(&policy, 0)));
        assert!(is_high_risk(score_resource(&open_ingress, 0)));
        assert!(is_high_risk(score_resource(&standalone_ingress, 0)));
    }

    #[test]
    fn no_ops_and_open_egress_do_not_receive_high_risk_scores() {
        let unchanged = resource("aws_kms_key", Action::NoOp, Value::Null, Value::Null);
        let open_egress = resource(
            "aws_security_group",
            Action::Update,
            Value::Null,
            json!({"egress": [{"cidr_blocks": ["0.0.0.0/0"]}]}),
        );

        assert!(!is_high_risk(score_resource(&unchanged, 10)));
        assert!(!is_high_risk(score_resource(&open_egress, 0)));
    }
}
