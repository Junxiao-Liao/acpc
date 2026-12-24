use base64::Engine;
use serde_json::Value;

use crate::tui_app::state::{ToolDiff, TranscriptItem};

pub(crate) const TOOL_OUTPUT_CAP: usize = 64 * 1024;

#[derive(Default)]
pub(crate) struct ToolDetailPatch {
    pub kind: Option<String>,
    pub input: Option<String>,
    pub replace_input: bool,
    pub output_append: Option<String>,
    pub output_replace: Option<String>,
    pub exit_code: Option<i32>,
    pub command: Option<String>,
    pub target: Option<String>,
    pub locations: Vec<String>,
    pub diffs: Vec<ToolDiff>,
    pub terminals: Vec<String>,
    pub replace_locations: bool,
    pub replace_diffs: bool,
}

pub(crate) fn patch_from_update(update: &Value) -> ToolDetailPatch {
    let kind = if update.get("kind").is_some() {
        Some(
            update
                .get("kind")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .unwrap_or("other")
                .to_owned(),
        )
    } else {
        None
    };
    let raw_input = update.get("rawInput").or_else(|| update.get("input"));
    let input = raw_input.and_then(format_input);
    let title_kind = update
        .get("title")
        .or_else(|| update.get("name"))
        .and_then(Value::as_str);
    let input_kind = kind.as_deref().or(title_kind);
    let (command, target) = raw_input
        .map(|input| primary_input_fields(input, input_kind))
        .unwrap_or_default();
    let raw_output_text = update
        .get("rawOutput")
        .map(|value| extract_text_value(value).unwrap_or_default());
    let content_text = update
        .get("content")
        .map(|value| extract_text_value(value).unwrap_or_default());
    let output_replace = match (raw_output_text, content_text) {
        (Some(raw), _) if !raw.is_empty() => Some(raw),
        (_, Some(content)) if !content.is_empty() => Some(content),
        (Some(raw), _) => Some(raw),
        (None, Some(content)) => Some(content),
        (None, None) => None,
    };
    let exit_code = update
        .get("rawOutput")
        .and_then(|output| {
            output
                .get("exitCode")
                .or_else(|| output.get("exit_code"))
                .or_else(|| output.get("exitStatus").and_then(|status| status.get("exitCode")))
        })
        .or_else(|| update.get("exitCode"))
        .or_else(|| update.get("exit_code"))
        .and_then(Value::as_i64)
        .map(|code| code as i32);
    let mut locations = Vec::new();
    collect_locations(update.get("locations"), &mut locations);
    collect_locations(update.get("location"), &mut locations);
    collect_locations(
        update.get("rawOutput").and_then(|output| output.get("locations")),
        &mut locations,
    );
    let mut diffs = Vec::new();
    collect_diffs(update.get("content"), &mut diffs);
    collect_diffs(update.get("rawOutput"), &mut diffs);
    collect_diffs(update.get("diff"), &mut diffs);
    let mut terminals = Vec::new();
    collect_terminal_ids(update.get("content"), &mut terminals);
    ToolDetailPatch {
        kind,
        input,
        replace_input: update.get("rawInput").is_some() || update.get("input").is_some(),
        output_append: None,
        output_replace,
        exit_code,
        command,
        target,
        locations: dedupe_strings(locations),
        diffs: dedupe_diffs(diffs),
        terminals: dedupe_strings(terminals),
        replace_locations: update.get("locations").is_some()
            || update.get("location").is_some(),
        replace_diffs: update.get("content").is_some()
            || update.get("rawOutput").is_some()
            || update.get("diff").is_some(),
    }
}

pub(crate) fn patch_from_chunk(update: &Value) -> ToolDetailPatch {
    let text = update
        .get("content")
        .and_then(extract_text_value)
        .or_else(|| update.get("output").and_then(extract_text_value))
        .or_else(|| update.get("rawOutput").and_then(extract_text_value))
        .or_else(|| {
            update
                .get("chunk")
                .and_then(Value::as_str)
                .map(str::to_owned)
        });
    let replace = update
        .get("sessionUpdate")
        .and_then(Value::as_str)
        .is_some_and(|kind| kind == "terminal_update");
    let exit_code = update
        .get("exitCode")
        .or_else(|| update.get("exit_code"))
        .or_else(|| {
            update
                .get("output")
                .and_then(|output| output.get("exitCode"))
        })
        .and_then(Value::as_i64)
        .map(|code| code as i32);
    let (output_append, output_replace) = if replace {
        (None, text.filter(|value| !value.is_empty()))
    } else {
        (text.filter(|value| !value.is_empty()), None)
    };
    let mut diffs = Vec::new();
    collect_diffs(update.get("content"), &mut diffs);
    let mut terminals = Vec::new();
    collect_terminal_ids(update.get("content"), &mut terminals);
    ToolDetailPatch {
        output_append,
        output_replace,
        exit_code,
        diffs: dedupe_diffs(diffs),
        terminals: dedupe_strings(terminals),
        ..ToolDetailPatch::default()
    }
}

pub(crate) fn patch_text_field(update: &Value, keys: &[&str], default: &str) -> Option<String> {
    keys.iter()
        .copied()
        .find(|key| update.get(*key).is_some())
        .map(|key| {
            update
                .get(key)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| default.to_owned())
        })
}

pub(crate) fn chunk_call_id(update: &Value) -> Option<String> {
    update
        .get("toolCallId")
        .or_else(|| update.get("tool_call_id"))
        .or_else(|| update.get("id"))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

pub(crate) fn apply_patch(
    item: &mut TranscriptItem,
    patch: ToolDetailPatch,
    title: Option<&str>,
    status: Option<&str>,
) {
    let TranscriptItem::Tool {
        title: existing_title,
        status: existing_status,
        kind: existing_kind,
        input: existing_input,
        output: existing_output,
        exit_code: existing_exit,
        command: existing_command,
        target: existing_target,
        locations: existing_locations,
        diffs: existing_diffs,
        ..
    } = item
    else {
        return;
    };
    if let Some(title) = title {
        *existing_title = title.to_owned();
    }
    if let Some(status) = status {
        *existing_status = status.to_owned();
    }
    if patch.kind.is_some() {
        *existing_kind = patch.kind;
    }
    if patch.replace_input {
        *existing_input = patch.input;
        *existing_command = patch.command;
        *existing_target = patch.target;
    } else {
        if patch.input.is_some() {
            *existing_input = patch.input;
        }
        if patch.command.is_some() {
            *existing_command = patch.command;
        }
        if patch.target.is_some() {
            *existing_target = patch.target;
        }
    }
    if let Some(text) = patch.output_replace {
        replace_bounded(existing_output, &text);
    }
    if let Some(text) = patch.output_append {
        append_bounded(existing_output, &text);
    }
    if patch.exit_code.is_some() {
        *existing_exit = patch.exit_code;
    }
    if patch.replace_locations {
        *existing_locations = patch.locations;
    } else {
        for location in patch.locations {
            if !existing_locations.contains(&location) {
                existing_locations.push(location);
            }
        }
    }
    if patch.replace_diffs {
        *existing_diffs = patch.diffs;
    } else {
        for diff in patch.diffs {
            if !existing_diffs.contains(&diff) {
                existing_diffs.push(diff);
            }
        }
    }
}

pub(crate) struct TerminalEventPatch {
    pub terminal_id: String,
    pub command: Option<String>,
    pub output_append: Option<Vec<u8>>,
    pub output_replace: Option<Vec<u8>>,
    pub exit_code: Option<i32>,
    pub exited: Option<bool>,
}

pub(crate) fn patch_from_terminal_event(update: &Value) -> Option<TerminalEventPatch> {
    let kind = update.get("sessionUpdate").and_then(Value::as_str)?;
    if !matches!(kind, "terminal_update" | "terminal_output_chunk") {
        return None;
    }
    let terminal_id = update
        .get("terminalId")
        .or_else(|| update.get("terminal_id"))
        .and_then(Value::as_str)?
        .to_owned();
    let command = update
        .get("command")
        .and_then(Value::as_str)
        .filter(|command| !command.trim().is_empty())
        .map(str::to_owned);
    let exit_code = update
        .get("exitStatus")
        .and_then(|status| status.get("exitCode").or_else(|| status.get("exit_code")))
        .or_else(|| update.get("exitCode"))
        .or_else(|| update.get("exit_code"))
        .and_then(Value::as_i64)
        .map(|code| code as i32);
    let exited = update
        .get("exitStatus")
        .map(|status| status.is_object());
    if kind == "terminal_output_chunk" {
        return Some(TerminalEventPatch {
            terminal_id,
            command,
            output_append: update.get("data").and_then(terminal_data_bytes),
            output_replace: None,
            exit_code,
            exited,
        });
    }
    let output_replace = update.get("output").map(|output| {
        if output.is_null() {
            Vec::new()
        } else {
            output
                .get("data")
                .and_then(terminal_data_bytes)
                .unwrap_or_default()
        }
    });
    Some(TerminalEventPatch {
        terminal_id,
        command,
        output_append: None,
        output_replace,
        exit_code,
        exited,
    })
}

fn terminal_data_bytes(value: &Value) -> Option<Vec<u8>> {
    let text = value.as_str()?;
    if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(text) {
        return Some(bytes);
    }
    Some(text.as_bytes().to_vec())
}

fn collect_terminal_ids(value: Option<&Value>, terminals: &mut Vec<String>) {
    let Some(value) = value else {
        return;
    };
    if let Some(items) = value.as_array() {
        for item in items {
            collect_terminal_ids(Some(item), terminals);
        }
        return;
    }
    let Some(object) = value.as_object() else {
        return;
    };
    if object
        .get("type")
        .and_then(Value::as_str)
        .is_some_and(|kind| kind.eq_ignore_ascii_case("terminal"))
        && let Some(id) = object
            .get("terminalId")
            .or_else(|| object.get("terminal_id"))
            .and_then(Value::as_str)
    {
        terminals.push(id.to_owned());
    }
    for nested in object.values() {
        if matches!(nested, Value::Object(_) | Value::Array(_)) {
            collect_terminal_ids(Some(nested), terminals);
        }
    }
}

fn extract_text_value(value: &Value) -> Option<String> {
    if let Some(text) = value.as_str() {
        return Some(text.to_owned());
    }
    if value.is_number() || value.is_boolean() {
        return Some(value.to_string());
    }
    if let Some(items) = value.as_array() {
        let pieces: Vec<String> = items
            .iter()
            .filter_map(extract_text_value)
            .filter(|piece| !piece.is_empty())
            .collect();
        return (!pieces.is_empty()).then(|| pieces.join("\n"));
    }
    let object = value.as_object()?;
    if let Some(text) = value.get("text").and_then(Value::as_str) {
        return Some(text.to_owned());
    }
    if let Some(text) = value
        .get("output")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
    {
        return Some(text.to_owned());
    }
    let mut pieces = Vec::new();
    for key in ["stdout", "stderr", "error", "message"] {
        if let Some(piece) = object.get(key).and_then(extract_text_value)
            && !piece.is_empty()
        {
            pieces.push(piece);
        }
    }
    for key in ["content", "result", "output", "resource", "data"] {
        if let Some(piece) = object.get(key).and_then(extract_text_value)
            && !piece.is_empty()
            && !pieces.contains(&piece)
        {
            pieces.push(piece);
        }
    }
    (!pieces.is_empty()).then(|| pieces.join("\n"))
}

fn primary_input_fields(input: &Value, kind: Option<&str>) -> (Option<String>, Option<String>) {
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

fn collect_locations(value: Option<&Value>, locations: &mut Vec<String>) {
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

fn collect_diffs(value: Option<&Value>, diffs: &mut Vec<ToolDiff>) {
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

fn dedupe_strings(values: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for value in values {
        if !out.contains(&value) {
            out.push(value);
        }
    }
    out
}

fn dedupe_diffs(values: Vec<ToolDiff>) -> Vec<ToolDiff> {
    let mut out = Vec::new();
    for value in values {
        if !out.contains(&value) {
            out.push(value);
        }
    }
    out
}

fn format_input(input: &Value) -> Option<String> {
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
