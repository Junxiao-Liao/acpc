pub(crate) use super::tool_detail_extract::{
    append_bounded, replace_bounded, tool_status_is_active, tool_status_is_failure,
};
use super::tool_detail_extract::{
    collect_diffs, collect_locations, dedupe_diffs, dedupe_strings, format_input,
    primary_input_fields,
};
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
    let (command, target) =
        raw_input.map_or_default(|input| primary_input_fields(input, input_kind));
    let raw_output_text = update.get("rawOutput").and_then(|value| {
        if value.is_null() {
            Some(String::new())
        } else {
            extract_text_value(value)
        }
    });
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
                .or_else(|| {
                    output
                        .get("exitStatus")
                        .and_then(|status| status.get("exitCode"))
                })
        })
        .or_else(|| update.get("exitCode"))
        .or_else(|| update.get("exit_code"))
        .and_then(Value::as_i64)
        .map(|code| code as i32);
    let mut locations = Vec::new();
    collect_locations(update.get("locations"), &mut locations);
    collect_locations(update.get("location"), &mut locations);
    collect_locations(
        update
            .get("rawOutput")
            .and_then(|output| output.get("locations")),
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
        replace_locations: update.get("locations").is_some() || update.get("location").is_some(),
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
                .map_or_else(|| default.to_owned(), str::to_owned)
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
    let exited = update.get("exitStatus").map(|status| status.is_object());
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
