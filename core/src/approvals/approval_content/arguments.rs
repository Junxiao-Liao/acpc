use serde_json::{Map, Value};

pub(super) fn written_out(arguments: &Value) -> String {
    match arguments {
        Value::Object(fields) => written_fields(fields.iter()),
        Value::Null => String::new(),
        other => plain_value(other),
    }
}

pub(super) fn written_fields<'a>(fields: impl Iterator<Item = (&'a String, &'a Value)>) -> String {
    fields
        .filter(|(_, value)| !value.is_null())
        .map(|(name, value)| written_field(name, value))
        .collect::<Vec<_>>()
        .join("\n")
}

fn written_field(name: &str, value: &Value) -> String {
    let text = plain_value(value);
    if text.contains('\n') {
        let indented = text
            .split('\n')
            .map(|line| format!("\n  {line}"))
            .collect::<String>();
        format!("{name}:{indented}")
    } else {
        format!("{name}: {text}")
    }
}

fn plain_value(value: &Value) -> String {
    match value {
        Value::String(text) => text.trim_end_matches('\n').to_owned(),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

pub(super) fn only_nested_object(fields: Map<String, Value>) -> Map<String, Value> {
    let mut entries = fields.into_iter();
    match (entries.next(), entries.next()) {
        (Some((_, Value::Object(nested))), None) => nested,
        (first, second) => first.into_iter().chain(second).chain(entries).collect(),
    }
}
