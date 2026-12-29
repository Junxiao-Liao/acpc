pub(crate) use super::fields::{
    append_shortened, append_shortened_bytes, shortened, tool_status_is_active,
};
use super::fields::{distinct, format_input, primary_input_fields, tool_diffs, tool_locations};
use super::images::{ImageFiles, ReceivedImage, images_in, is_image};
use acpc_protocol::tool_call::readable_arguments;
use base64::Engine;
use serde_json::Value;

use crate::tui_app::state::{ToolCall, ToolDiff};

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
    pub images: Vec<ReceivedImage>,
    pub replace_locations: bool,
    pub replace_diffs: bool,
}

pub(crate) fn patch_from_update(update: &Value) -> ToolDetailPatch {
    let kind = update.get("kind").is_some().then(|| {
        update
            .get("kind")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .unwrap_or("other")
            .to_owned()
    });
    let raw_input = update
        .get("rawInput")
        .or_else(|| update.get("input"))
        .map(readable_arguments);
    let raw_input = raw_input.as_deref();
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
                    let status = output.get("exitStatus")?;
                    status.get("exitCode")
                })
        })
        .or_else(|| update.get("exitCode"))
        .or_else(|| update.get("exit_code"))
        .and_then(Value::as_i64)
        .map(|code| code as i32);
    let output_locations = update
        .get("rawOutput")
        .and_then(|output| output.get("locations"));
    let locations = [
        update.get("locations"),
        update.get("location"),
        output_locations,
    ]
    .into_iter()
    .flat_map(tool_locations)
    .collect();
    let diffs = ["content", "rawOutput", "diff"]
        .into_iter()
        .flat_map(|field| tool_diffs(update.get(field)))
        .collect();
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
        locations: distinct(locations),
        diffs: distinct(diffs),
        terminals: distinct(terminals),
        images: ["content", "rawOutput"]
            .into_iter()
            .flat_map(|field| images_in(update.get(field)))
            .collect(),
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
            let output = update.get("output")?;
            output.get("exitCode")
        })
        .and_then(Value::as_i64)
        .map(|code| code as i32);
    let (output_append, output_replace) = if replace {
        (None, text.filter(|value| !value.is_empty()))
    } else {
        (text.filter(|value| !value.is_empty()), None)
    };
    let diffs = tool_diffs(update.get("content"));
    let mut terminals = Vec::new();
    collect_terminal_ids(update.get("content"), &mut terminals);
    ToolDetailPatch {
        output_append,
        output_replace,
        exit_code,
        diffs: distinct(diffs),
        terminals: distinct(terminals),
        images: images_in(update.get("content")),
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
    call: &mut ToolCall,
    patch: ToolDetailPatch,
    title: Option<&str>,
    status: Option<&str>,
    files: &ImageFiles,
) {
    if let Some(title) = title {
        title.clone_into(&mut call.title);
    }
    if let Some(status) = status {
        status.clone_into(&mut call.status);
    }
    if patch.kind.is_some() {
        call.kind = patch.kind;
    }
    if patch.replace_input || patch.input.is_some() {
        call.input = patch.input;
    }
    if patch.replace_input || patch.command.is_some() {
        call.command = patch.command;
    }
    if patch.replace_input || patch.target.is_some() {
        call.target = patch.target;
    }
    if let Some(text) = patch.output_replace {
        call.output = shortened(text);
    }
    if let Some(text) = patch.output_append {
        append_shortened(&mut call.output, &text);
    }
    if patch.exit_code.is_some() {
        call.exit_code = patch.exit_code;
    }
    if patch.replace_locations {
        call.locations = patch.locations;
    } else {
        add_missing(&mut call.locations, patch.locations);
    }
    let images = files.shown(&patch.images);
    if patch.replace_diffs && !images.is_empty() {
        call.images = images;
    } else {
        add_missing(&mut call.images, images);
    }
    if patch.replace_diffs {
        call.diffs = patch.diffs;
    } else {
        add_missing(&mut call.diffs, patch.diffs);
    }
}

fn add_missing<T: PartialEq>(known: &mut Vec<T>, found: Vec<T>) {
    for item in found {
        if !known.contains(&item) {
            known.push(item);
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
    let exited = update.get("exitStatus").map(serde_json::Value::is_object);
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
    let object = value.as_object().filter(|fields| !is_image(fields))?;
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
