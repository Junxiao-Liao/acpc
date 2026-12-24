use serde_json::Value;

pub(crate) const MAX_STREAM_MESSAGES: usize = 64;
pub(crate) const MAX_MESSAGE_ID_BYTES: usize = 256;

pub(crate) fn message_id(update: &Value) -> &str {
    update
        .get("messageId")
        .and_then(Value::as_str)
        .unwrap_or("")
}

pub(crate) fn chunk_text(update: &Value) -> Option<String> {
    let content = update.get("content")?;
    if content.is_array() {
        return Some(full_text(content));
    }
    content_text(content).map(str::to_owned)
}

pub(crate) fn content_text(content: &Value) -> Option<&str> {
    if let Some(text) = content.as_str() {
        return Some(text);
    }
    let kind = content.get("type").and_then(Value::as_str);
    if kind.is_none() || kind == Some("text") {
        if let Some(text) = content.get("text").and_then(Value::as_str) {
            return Some(text);
        }
        if let Some(nested) = content.get("content") {
            return content_text(nested);
        }
    }
    None
}

pub(crate) fn full_text(content: &Value) -> String {
    if let Some(parts) = content.as_array() {
        return parts
            .iter()
            .filter_map(content_text)
            .collect::<Vec<_>>()
            .join("");
    }
    content_text(content).unwrap_or_default().to_owned()
}
