use acpc_protocol::approval_content::mentions_path_or_shortened;
use serde_json::Value;

use super::fields::{COMMAND_KEYS, TARGET_KEYS};
use crate::tui_app::state::ToolCall;
use crate::tui_app::text_sanitize::sanitize_terminal_text;

const CHANGE_KEYS: [&str; 11] = [
    "old_string",
    "new_string",
    "old_text",
    "new_text",
    "oldText",
    "newText",
    "content",
    "patch",
    "diff",
    "edits",
    "changes",
];

pub(super) fn arguments_beyond(heading: &str, call: &ToolCall) -> Vec<String> {
    let Some(input) = call.input.as_deref().map(str::trim) else {
        return Vec::new();
    };
    match serde_json::from_str::<Value>(input) {
        Ok(Value::Object(fields)) => fields
            .iter()
            .filter(|(name, value)| !is_shown_elsewhere(heading, call, name, value))
            .flat_map(|(name, value)| argument_lines(name, value))
            .collect(),
        _ if heading.contains(input) => Vec::new(),
        _ => sanitized_lines(input),
    }
}

fn is_shown_elsewhere(heading: &str, call: &ToolCall, name: &str, value: &Value) -> bool {
    let in_command = call.command.is_some() && (name == "shell" || COMMAND_KEYS.contains(&name));
    let in_changes = !call.diffs.is_empty() && CHANGE_KEYS.contains(&name);
    let says_nothing = match value {
        Value::Null => true,
        Value::String(text) => {
            let text = text.trim();
            text.is_empty()
                || mentions_path_or_shortened(heading, text)
                || (TARGET_KEYS.contains(&name) && heading.contains(text))
        }
        Value::Array(items) => items.is_empty(),
        Value::Object(fields) => fields.is_empty(),
        _ => false,
    };
    in_command || in_changes || says_nothing
}

fn argument_lines(name: &str, value: &Value) -> Vec<String> {
    let text = match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    let mut lines = sanitized_lines(&text);
    if let [line] = lines.as_mut_slice() {
        return vec![format!("{name}: {line}")];
    }
    std::iter::once(format!("{name}:"))
        .chain(lines.into_iter().map(|line| format!("  {line}")))
        .collect()
}

fn sanitized_lines(text: &str) -> Vec<String> {
    sanitize_terminal_text(text)
        .lines()
        .map(str::to_owned)
        .collect()
}
