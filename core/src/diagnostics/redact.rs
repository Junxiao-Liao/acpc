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

const ASSIGNED_SECRETS: [(&str, &[char]); 5] = [
    ("api_key", &['=', ':']),
    ("access_token", &['=', ':']),
    ("refresh_token", &['=', ':']),
    ("secret", &['=']),
    ("password", &['=']),
];
const LEAST_KEY_CHARACTERS: usize = 16;
const MASK: &str = "***";

pub fn mask_secret_values(line: &str) -> String {
    let mut shown = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(first) = rest.chars().next() {
        let at_word_start = !shown.ends_with(|ch: char| ch.is_ascii_alphanumeric());
        let taken = if is_address(rest) {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            shown.push_str(rest.get(..end).unwrap_or(rest));
            end
        } else if at_word_start && let Some(end) = end_of_provider_key(rest) {
            shown.push_str(MASK);
            end
        } else if let Some(start) = start_of_secret_value(rest, at_word_start) {
            let value = rest.get(start..).unwrap_or_default();
            let length = if is_address(value) {
                0
            } else {
                value.find(ends_a_value).unwrap_or(value.len())
            };
            shown.push_str(rest.get(..start).unwrap_or_default());
            if length > 0 {
                shown.push_str(MASK);
            }
            start + length
        } else {
            shown.push(first);
            first.len_utf8()
        };
        rest = rest.get(taken..).unwrap_or_default();
    }
    shown
}

fn is_address(text: &str) -> bool {
    text.starts_with("https://") || text.starts_with("http://")
}

fn end_of_provider_key(text: &str) -> Option<usize> {
    let key = text.strip_prefix("sk-")?;
    let length = key
        .find(|ch: char| !(ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_')))
        .unwrap_or(key.len());
    (length >= LEAST_KEY_CHARACTERS).then_some("sk-".len() + length)
}

fn start_of_secret_value(text: &str, at_word_start: bool) -> Option<usize> {
    let after = |name: &str| {
        let _ = text
            .get(..name.len())
            .filter(|start| start.eq_ignore_ascii_case(name))?;
        text.get(name.len()..)
    };
    let value = after("bearer ")
        .filter(|_| at_word_start)
        .or_else(|| {
            ASSIGNED_SECRETS.into_iter().find_map(|(name, separators)| {
                after(name)?
                    .trim_start_matches(['"', '\'', ' '])
                    .strip_prefix(separators)
            })
        })?
        .trim_start_matches(['"', '\'', ' ']);
    Some(text.len() - value.len())
}

fn ends_a_value(ch: char) -> bool {
    ch.is_whitespace() || matches!(ch, '"' | '\'' | ',' | ';' | '&')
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
