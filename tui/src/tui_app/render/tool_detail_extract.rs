use serde_json::Value;

use crate::tui_app::state::ToolDiff;
use super::tool_detail::TOOL_OUTPUT_CAP;

pub(super) fn primary_input_fields(input: &Value, kind: Option<&str>) -> (Option<String>, Option<String>) {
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

pub(super) fn collect_locations(value: Option<&Value>, locations: &mut Vec<String>) {
    let Some(value) = value else {
        return;
    };
    if let Some(path) = value.as_str() {
        locations.push(path.to_owned());
        return;
    }
    if let Some(items) = value.as_array() {
        for item in items {
            collect_locations(Some(item), locations);
        }
        return;
    }
    let Some(object) = value.as_object() else {
        return;
    };
    if let Some(path) = object
        .get("path")
        .or_else(|| object.get("file"))
        .or_else(|| object.get("uri"))
        .and_then(Value::as_str)
    {
        let mut location = path.to_owned();
        if let Some(line) = object
            .get("line")
            .or_else(|| object.get("lineNumber"))
            .and_then(Value::as_u64)
        {
            location.push(':');
            location.push_str(&line.to_string());
            if let Some(column) = object
                .get("column")
                .or_else(|| object.get("columnNumber"))
                .and_then(Value::as_u64)
            {
                location.push(':');
                location.push_str(&column.to_string());
            }
        }
        locations.push(location);
    }
}

pub(super) fn collect_diffs(value: Option<&Value>, diffs: &mut Vec<ToolDiff>) {
    let Some(value) = value else {
        return;
    };
    if let Some(items) = value.as_array() {
        for item in items {
            collect_diffs(Some(item), diffs);
        }
        return;
    }
    let Some(object) = value.as_object() else {
        return;
    };
    let typed_diff = object
        .get("type")
        .and_then(Value::as_str)
        .is_some_and(|kind| kind.eq_ignore_ascii_case("diff"));
    let legacy_diff = object.contains_key("path")
        && (object.contains_key("oldText") || object.contains_key("newText"));
    if legacy_diff {
        let path = object
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let old_text = object
            .get("oldText")
            .or_else(|| object.get("old_text"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let new_text = object
            .get("newText")
            .or_else(|| object.get("new_text"))
            .and_then(Value::as_str)
            .unwrap_or("");
        diffs.push(ToolDiff {
            path: path.to_owned(),
            old_text: bounded_copy(old_text),
            new_text: bounded_copy(new_text),
            patch: String::new(),
        });
    } else if typed_diff {
        let patch = object
            .get("patch")
            .and_then(diff_patch_text)
            .map(bounded_copy)
            .unwrap_or_default();
        let mut paths = Vec::new();
        collect_diff_paths(object.get("changes"), &mut paths);
        if let Some(path) = object.get("path").and_then(Value::as_str)
            && !paths.iter().any(|existing| existing == path)
        {
            paths.push(path.to_owned());
        }
        let path = paths.first().cloned().unwrap_or_default();
        if !patch.is_empty() || !path.is_empty() {
            diffs.push(ToolDiff {
                path,
                old_text: String::new(),
                new_text: String::new(),
                patch,
            });
        }
    }
    for nested in object.values() {
        if matches!(nested, Value::Object(_) | Value::Array(_)) {
            collect_diffs(Some(nested), diffs);
        }
    }
}

fn diff_patch_text(value: &Value) -> Option<&str> {
    value
        .as_str()
        .or_else(|| value.get("text").and_then(Value::as_str))
}

fn collect_diff_paths(value: Option<&Value>, paths: &mut Vec<String>) {
    let Some(value) = value else {
        return;
    };
    if let Some(items) = value.as_array() {
        for item in items {
            collect_diff_paths(Some(item), paths);
        }
        return;
    }
    let Some(object) = value.as_object() else {
        return;
    };
    if let Some(path) = object.get("path").and_then(Value::as_str)
        && !paths.iter().any(|existing| existing == path)
    {
        paths.push(path.to_owned());
    }
    for nested in object.values() {
        if matches!(nested, Value::Object(_) | Value::Array(_)) {
            collect_diff_paths(Some(nested), paths);
        }
    }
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
