use acpc_protocol::events::Event;
use serde_json::{Map, Value};

const MERGED_TEXT_BYTES: usize = 16 * 1024;
const TEXT_CHUNKS: [&str; 2] = ["agent_message_chunk", "agent_thought_chunk"];
const OUTPUT_FIELDS: [&str; 2] = ["content", "rawOutput"];
const RUNNING: [&str; 2] = ["pending", "in_progress"];

type Fields = Map<String, Value>;

pub(super) fn comes_from_worker(event: &Event, lead: &str) -> bool {
    matches!(event, Event::OrchestrationUpdate { session_id, .. } if session_id != lead)
}

pub(super) fn is_stream(event: &Event) -> bool {
    fields_of(event).and_then(kind_of).is_some_and(|kind| {
        TEXT_CHUNKS.contains(&kind)
            || ["tool_call", "tool_call_update", "terminal_update"].contains(&kind)
    })
}

pub(super) fn is_followed_by_more(event: &Event) -> bool {
    let Some(fields) = fields_of(event) else {
        return false;
    };
    match kind_of(fields) {
        Some("tool_call_update") => {
            let status = fields.get("status").and_then(Value::as_str);
            status.is_none_or(|status| RUNNING.contains(&status))
        }
        Some("terminal_update") => !fields.contains_key("exitStatus"),
        Some(kind) => TEXT_CHUNKS.contains(&kind),
        None => false,
    }
}

pub(super) fn sender_of(event: &Event) -> Option<&str> {
    match event {
        Event::OrchestrationUpdate { session_id, .. } => Some(session_id),
        _ => None,
    }
}

pub(super) fn merge_later(earlier: &mut Event, later: &Event) -> bool {
    if sender_of(earlier) != sender_of(later) {
        return false;
    }
    let (Some(shown), Some(added)) = (fields_of_mut(earlier), fields_of(later)) else {
        return false;
    };
    if kind_of(shown) != kind_of(added) {
        return false;
    }
    match kind_of(added) {
        Some("tool_call_update") => overlay(shown, added, "toolCallId"),
        Some("terminal_update") => overlay(shown, added, "terminalId"),
        Some(kind) if TEXT_CHUNKS.contains(&kind) => join_text(shown, added),
        _ => false,
    }
}

fn fields_of(event: &Event) -> Option<&Fields> {
    match event {
        Event::AgentUpdate { update } | Event::OrchestrationUpdate { update, .. } => {
            update.as_object()
        }
        _ => None,
    }
}

fn fields_of_mut(event: &mut Event) -> Option<&mut Fields> {
    match event {
        Event::AgentUpdate { update } | Event::OrchestrationUpdate { update, .. } => {
            update.as_object_mut()
        }
        _ => None,
    }
}

fn kind_of(fields: &Fields) -> Option<&str> {
    fields.get("sessionUpdate").and_then(Value::as_str)
}

fn join_text(shown: &mut Fields, added: &Fields) -> bool {
    let is_same_message = shown.len() == added.len()
        && added.iter().all(|(field, value)| match field.as_str() {
            "content" => true,
            "_meta" => shown.contains_key(field),
            _ => shown.get(field) == Some(value),
        });
    let (Some(text), Some(added_text)) = (plain_text(shown), plain_text(added)) else {
        return false;
    };
    if !is_same_message || text.len() + added_text.len() > MERGED_TEXT_BYTES {
        return false;
    }
    if let Some(Value::String(text)) = shown
        .get_mut("content")
        .and_then(|content| content.get_mut("text"))
    {
        text.push_str(added_text);
    }
    let meta = added.get_key_value("_meta");
    shown.extend(meta.map(|(field, meta)| (field.clone(), meta.clone())));
    true
}

fn plain_text(fields: &Fields) -> Option<&str> {
    let content = fields.get("content")?.as_object()?;
    let is_plain = content.len() == 2 && content.get("type")?.as_str()? == "text";
    content.get("text")?.as_str().filter(|_| is_plain)
}

fn overlay(shown: &mut Fields, added: &Fields, id: &str) -> bool {
    let is_same_call =
        added.get(id).is_some_and(Value::is_string) && shown.get(id) == added.get(id);
    let brings_output = OUTPUT_FIELDS.iter().any(|field| added.contains_key(*field));
    let replaces = |(field, before): (&String, &Value)| match added.get(field) {
        Some(after) if before == after => true,
        Some(after) => !is_empty(after) && (field != "content" || is_only_text(before)),
        None => !(brings_output && OUTPUT_FIELDS.contains(&field.as_str())),
    };
    let can_replace = is_same_call && shown.iter().all(replaces);
    if can_replace {
        shown.extend(added.clone());
    }
    can_replace
}

fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.is_empty(),
        Value::Array(items) => items.is_empty(),
        Value::Object(fields) => fields.is_empty(),
        _ => false,
    }
}

fn is_only_text(content: &Value) -> bool {
    let is_text = |item: &Value| {
        let inner = item.get("content").unwrap_or(item);
        inner.get("type").and_then(Value::as_str) == Some("text")
    };
    match content {
        Value::Array(items) => items.iter().all(is_text),
        item => is_text(item),
    }
}
