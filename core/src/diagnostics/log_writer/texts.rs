use serde_json::{Map, Value};

use crate::diagnostics::{LogFields, mask_secret_values};

const EVENT_BYTES: usize = 200;
const MESSAGE_BYTES: usize = 2 * 1024;
const DETAILS_BYTES: usize = 4 * 1024;
const TEXT_IN_DETAILS_BYTES: usize = 2 * 1024;
const TEXT_IN_LONG_DETAILS_BYTES: usize = 200;

pub(super) fn short_event(event: &str) -> String {
    start_of(event, EVENT_BYTES).to_owned()
}

pub(super) fn short_message(message: &str) -> String {
    start_of(&mask_secret_values(message), MESSAGE_BYTES).to_owned()
}

pub(super) fn short_details(fields: &LogFields, details: Value) -> Option<String> {
    let mut all = Map::new();
    let named = [
        ("worker", fields.worker.as_deref()),
        ("harness_id", fields.harness_id.as_deref()),
    ];
    for (name, value) in named {
        if let Some(value) = value {
            all.insert(name.to_owned(), Value::from(value));
        }
    }
    match details {
        Value::Object(details) => all.extend(details),
        Value::Null => {}
        other => drop(all.insert("details".to_owned(), other)),
    }
    all.retain(|_, value| !value.is_null());
    if all.is_empty() {
        return None;
    }
    let details = Value::Object(all);
    [TEXT_IN_DETAILS_BYTES, TEXT_IN_LONG_DETAILS_BYTES]
        .into_iter()
        .map(|longest| with_short_texts(&details, longest).to_string())
        .find(|text| text.len() <= DETAILS_BYTES)
}

fn with_short_texts(value: &Value, longest: usize) -> Value {
    match value {
        Value::String(text) => Value::from(end_of(&mask_secret_values(text), longest)),
        Value::Array(items) => items
            .iter()
            .map(|item| with_short_texts(item, longest))
            .collect(),
        Value::Object(fields) => fields
            .iter()
            .map(|(name, value)| (name.clone(), with_short_texts(value, longest)))
            .collect(),
        other => other.clone(),
    }
}

fn start_of(text: &str, longest: usize) -> &str {
    text.get(..text.floor_char_boundary(longest))
        .unwrap_or(text)
}

fn end_of(text: &str, longest: usize) -> &str {
    text.get(text.ceil_char_boundary(text.len().saturating_sub(longest))..)
        .unwrap_or(text)
}
