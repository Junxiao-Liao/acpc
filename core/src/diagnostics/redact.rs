use std::sync::{Mutex, OnceLock};

static REGISTERED_SECRETS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();

fn secrets() -> &'static Mutex<Vec<String>> {
    REGISTERED_SECRETS.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn register_secret(secret: impl Into<String>) {
    let secret = secret.into();
    if secret.len() < 8 {
        return;
    }
    if let Ok(mut guard) = secrets().lock()
        && !guard.contains(&secret)
    {
        guard.push(secret);
    }
}

pub fn redact_secrets(input: &str) -> String {
    let mut text = input.to_owned();
    if let Ok(guard) = secrets().lock() {
        for secret in guard.iter() {
            text = text.replace(secret.as_str(), "[redacted]");
        }
    }
    redact_bearer_tokens(&text)
}

fn redact_bearer_tokens(input: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let mut output = String::with_capacity(input.len());
    let mut cursor = 0;
    while let Some(found) = lower[cursor..].find("bearer ") {
        let start = cursor + found;
        let token_start = start + "bearer ".len();
        let preceded = start > 0 && input[..start].chars().last().is_some_and(is_token_char);
        output.push_str(&input[cursor..token_start]);
        if preceded {
            cursor = token_start;
            continue;
        }
        let token_len = input[token_start..]
            .find(|ch: char| !is_token_char(ch))
            .unwrap_or(input.len() - token_start);
        if token_len > 0 {
            output.push_str("[redacted]");
        }
        cursor = token_start + token_len;
    }
    output.push_str(&input[cursor..]);
    output
}

fn is_token_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '=' | '+' | '/')
}

pub fn redact_json_value(value: &serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::String(text) => serde_json::Value::String(redact_secrets(text)),
        serde_json::Value::Array(items) => {
            serde_json::Value::Array(items.iter().map(redact_json_value).collect())
        }
        serde_json::Value::Object(map) => serde_json::Value::Object(
            map.iter()
                .map(|(key, value)| {
                    if is_sensitive_key(key) {
                        (
                            key.clone(),
                            serde_json::Value::String("[redacted]".to_owned()),
                        )
                    } else {
                        (key.clone(), redact_json_value(value))
                    }
                })
                .collect(),
        ),
        other => other.clone(),
    }
}

fn is_sensitive_key(key: &str) -> bool {
    let normalized = key.to_ascii_lowercase().replace(['-', '_'], "");
    matches!(
        normalized.as_str(),
        "authorization"
            | "token"
            | "accesstoken"
            | "refreshtoken"
            | "apikey"
            | "secret"
            | "password"
            | "passwd"
            | "credentials"
            | "sessiontoken"
            | "bearertoken"
    )
}
