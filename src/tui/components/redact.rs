use serde_json::{Map, Value};

const REDACTED: &str = "[REDACTED]";

pub fn redact_sensitive(value: &Value, sensitivity: &Value) -> Value {
    if sensitivity == &Value::Bool(true) {
        return Value::String(REDACTED.to_owned());
    }

    match value {
        Value::Object(object) => {
            let sensitivity_object = sensitivity.as_object();
            let mut redacted = Map::new();
            for (key, value) in object {
                let field_mask = sensitivity_object
                    .and_then(|mask| mask.get(key))
                    .unwrap_or(&Value::Null);
                let value = if is_sensitive_name(key) {
                    Value::String(REDACTED.to_owned())
                } else {
                    redact_sensitive(value, field_mask)
                };
                redacted.insert(key.clone(), value);
            }
            Value::Object(redacted)
        }
        Value::Array(values) => {
            let masks = sensitivity.as_array();
            Value::Array(
                values
                    .iter()
                    .enumerate()
                    .map(|(index, value)| {
                        let mask = masks
                            .and_then(|masks| masks.get(index))
                            .unwrap_or(&Value::Null);
                        redact_sensitive(value, mask)
                    })
                    .collect(),
            )
        }
        _ => value.clone(),
    }
}

fn is_sensitive_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [
        "password",
        "passwd",
        "secret",
        "token",
        "private_key",
        "credential",
    ]
    .iter()
    .any(|marker| name.contains(marker))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn redacts_sensitive_mask_fields_recursively() {
        let value = json!({
            "database": {
                "password": "do-not-show",
                "host": "db.internal"
            },
            "items": [
                {"token": "array-secret", "label": "visible"},
                "also-hidden"
            ]
        });
        let mask = json!({
            "database": {
                "password": true
            },
            "items": [
                {"token": true},
                true
            ]
        });

        assert_eq!(
            redact_sensitive(&value, &mask),
            json!({
                "database": {
                    "password": "[REDACTED]",
                    "host": "db.internal"
                },
                "items": [
                    {"token": "[REDACTED]", "label": "visible"},
                    "[REDACTED]"
                ]
            })
        );
    }

    #[test]
    fn redacts_common_secret_fields_without_a_mask() {
        let value = json!({
            "api_token": "do-not-show",
            "region": "us-east-1"
        });

        assert_eq!(
            redact_sensitive(&value, &Value::Null),
            json!({
                "api_token": "[REDACTED]",
                "region": "us-east-1"
            })
        );
    }
}
