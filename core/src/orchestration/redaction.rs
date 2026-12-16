use serde_json::Value;

pub(crate) fn redact_text(text: &str, secrets: &[String]) -> String {
    let mut text = text.to_owned();
    for secret in secrets.iter().filter(|secret| !secret.is_empty()) {
        text = text.replace(secret, "[redacted delegation secret]");
    }
    text
}

pub(crate) fn redact_update(update: &Value, secrets: &[String]) -> Value {
    fn redact_value(value: &Value, secrets: &[String]) -> Value {
        match value {
            Value::String(text) => Value::String(redact_text(text, secrets)),
            Value::Array(items) => Value::Array(
                items
                    .iter()
                    .map(|item| redact_value(item, secrets))
                    .collect(),
            ),
            Value::Object(map) => Value::Object(
                map.iter()
                    .map(|(key, value)| (key.clone(), redact_value(value, secrets)))
                    .collect(),
            ),
            _ => value.clone(),
        }
    }
    redact_value(update, secrets)
}
