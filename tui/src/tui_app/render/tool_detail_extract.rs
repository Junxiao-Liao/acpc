use acpc_protocol::tool_call::{file_changes, locations};
use serde_json::Value;

use super::tool_detail::TOOL_OUTPUT_CAP;
use crate::tui_app::state::ToolDiff;

pub(super) fn primary_input_fields(
    input: &Value,
    kind: Option<&str>,
) -> (Option<String>, Option<String>) {
    if let Some(text) = input.as_str() {
        return (Some(text.to_owned()), None);
    }
    let Some(object) = input.as_object() else {
        return (None, None);
    };
    let command = [
        "command",
        "cmd",
        "commandLine",
        "command_line",
        "shellCommand",
        "shell_command",
    ]
    .iter()
    .find_map(|key| object.get(*key).and_then(input_value_text));
    let target = [
        "path",
        "filePath",
        "file_path",
        "filepath",
        "file",
        "pattern",
        "query",
        "url",
        "uri",
    ]
    .iter()
    .find_map(|key| object.get(*key).and_then(input_value_text));
    let fallback_command = if command.is_none() && kind.is_some_and(is_command_kind) {
        input_value_text(input)
    } else {
        None
    };
    (command.or(fallback_command), target)
}

fn input_value_text(value: &Value) -> Option<String> {
    if let Some(text) = value.as_str() {
        return (!text.trim().is_empty()).then(|| text.to_owned());
    }
    if let Some(items) = value.as_array() {
        let parts: Vec<String> = items.iter().filter_map(input_value_text).collect();
        return (!parts.is_empty()).then(|| parts.join(" "));
    }
    None
}

fn is_command_kind(kind: &str) -> bool {
    let lower = kind.to_ascii_lowercase();
    ["shell", "bash", "terminal", "execute", "command", "run"]
        .iter()
        .any(|needle| lower.contains(needle))
}

pub(super) fn tool_locations(value: Option<&Value>) -> Vec<String> {
    value.map_or_default(locations)
}

pub(super) fn tool_diffs(value: Option<&Value>) -> Vec<ToolDiff> {
    value
        .map_or_default(file_changes)
        .into_iter()
        .map(|change| ToolDiff {
            path: change.paths.first().copied().unwrap_or_default().to_owned(),
            old_text: bounded_copy(change.old_text),
            new_text: bounded_copy(change.new_text),
            patch: bounded_copy(change.patch),
        })
        .collect()
}

pub(super) fn dedupe_strings(values: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for value in values {
        if !out.contains(&value) {
            out.push(value);
        }
    }
    out
}

pub(super) fn dedupe_diffs(values: Vec<ToolDiff>) -> Vec<ToolDiff> {
    let mut out = Vec::new();
    for value in values {
        if !out.contains(&value) {
            out.push(value);
        }
    }
    out
}

pub(super) fn format_input(input: &Value) -> Option<String> {
    if input.is_null() {
        return None;
    }
    if let Some(text) = input.as_str() {
        return Some(bounded_copy(text));
    }
    let compact = serde_json::to_string(input).unwrap_or_default();
    if compact.is_empty() || compact == "{}" || compact == "null" {
        return None;
    }
    Some(bounded_copy(&pretty_json(input)))
}

fn pretty_json(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| String::new())
}

pub(crate) fn append_bounded(output: &mut String, addition: &str) {
    if addition.is_empty() {
        return;
    }
    if output.len() >= TOOL_OUTPUT_CAP {
        return;
    }
    let remaining = TOOL_OUTPUT_CAP - output.len();
    if addition.len() <= remaining {
        output.push_str(addition);
    } else {
        let mut end = remaining;
        while end > 0 && !addition.is_char_boundary(end) {
            end -= 1;
        }
        output.push_str(&addition[..end]);
    }
}

pub(crate) fn replace_bounded(output: &mut String, replacement: &str) {
    output.clear();
    append_bounded(output, replacement);
}

fn bounded_copy(text: &str) -> String {
    let mut out = String::new();
    append_bounded(&mut out, text);
    out
}

pub(crate) fn tool_status_is_active(status: &str) -> bool {
    !matches!(
        status,
        "completed" | "done" | "ok" | "failed" | "error" | "cancelled"
    )
}

pub(crate) fn tool_status_is_failure(status: &str) -> bool {
    matches!(status, "failed" | "error")
}
