use acpc_protocol::tool_call::{file_changes, locations};
use rust_i18n::t;
use serde_json::Value;

use super::changes::tool_diff;
use crate::strings::app;
use crate::tui_app::state::ToolDiff;
use crate::tui_app::transcript_folds::line_count_label;

pub(super) const COMMAND_KEYS: [&str; 6] = [
    "command",
    "cmd",
    "commandLine",
    "command_line",
    "shellCommand",
    "shell_command",
];
pub(super) const TARGET_KEYS: [&str; 9] = [
    "path",
    "filePath",
    "file_path",
    "filepath",
    "file",
    "pattern",
    "query",
    "url",
    "uri",
];
const KEPT_START: usize = 1024 * 1024;
const KEPT_END: usize = 3 * 1024 * 1024;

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
    let first_of = |keys: &[&str]| {
        keys.iter()
            .find_map(|key| object.get(*key).and_then(input_value_text))
    };
    let command = first_of(&COMMAND_KEYS);
    let target = first_of(&TARGET_KEYS);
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
        .iter()
        .map(tool_diff)
        .collect()
}

pub(super) fn distinct<T: PartialEq>(values: Vec<T>) -> Vec<T> {
    values.into_iter().fold(Vec::new(), |mut kept, value| {
        if !kept.contains(&value) {
            kept.push(value);
        }
        kept
    })
}

pub(super) fn format_input(input: &Value) -> Option<String> {
    if input.is_null() {
        return None;
    }
    if let Some(text) = input.as_str() {
        return Some(shortened(text.to_owned()));
    }
    let compact = serde_json::to_string(input).unwrap_or_default();
    if compact.is_empty() || compact == "{}" || compact == "null" {
        return None;
    }
    Some(shortened(pretty_json(input)))
}

fn pretty_json(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| String::new())
}

pub(crate) fn append_shortened(text: &mut String, addition: &str) {
    text.push_str(addition);
    if text.len() <= 2 * (KEPT_START + KEPT_END) {
        return;
    }
    let (start, left_out_before) = earlier_note(text).unwrap_or_else(|| {
        let start = text.floor_char_boundary(KEPT_START);
        (text[..start].rfind('\n').map_or(start, |at| at + 1), 0)
    });
    let end = text.ceil_char_boundary(text.len() - KEPT_END);
    let end = text[end..].find('\n').map_or(end, |at| end + at + 1);
    let count = left_out_before + text[start..end].lines().count();
    let line_break = if text[..start].ends_with('\n') {
        ""
    } else {
        "\n"
    };
    let note = format!("{line_break}{}\n", lines_not_shown(count));
    text.replace_range(start..end, &note);
}

pub(crate) fn append_shortened_bytes(output: &mut Vec<u8>, addition: &[u8]) {
    output.extend_from_slice(addition);
    if output.len() > 2 * (KEPT_START + KEPT_END) {
        *output = shortened(String::from_utf8_lossy(output).into_owned()).into_bytes();
    }
}

pub(crate) fn shortened(mut text: String) -> String {
    append_shortened(&mut text, "");
    text
}

fn earlier_note(text: &str) -> Option<(usize, usize)> {
    let longest_note = lines_not_shown(usize::MAX).len();
    let beginning = &text[..text.floor_char_boundary(KEPT_START + longest_note + 1)];
    beginning.rmatch_indices('[').find_map(|(start, _)| {
        let line = beginning[start..].lines().next()?;
        let count = line
            .split(|ch: char| !ch.is_ascii_digit())
            .find_map(|number| number.parse().ok())?;
        (lines_not_shown(count) == line).then_some((start, count - 1))
    })
}

fn lines_not_shown(count: usize) -> String {
    t!(app::LINES_NOT_SHOWN, lines = line_count_label(count)).into_owned()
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
