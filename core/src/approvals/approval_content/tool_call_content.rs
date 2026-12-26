use acpc_protocol::approval_content::{ApprovalContent, mentions_path};
use acpc_protocol::hidden_characters::spell_out_hidden_characters;
use acpc_protocol::tool_call::{FileChange, file_changes, locations};
use serde_json::{Map, Value};

use super::arguments::{only_nested_object, written_fields, written_out};
use super::changed_lines::changed_lines;
use super::size_limit::limited_line;
use super::{command_item, full_text};
use crate::orchestration::permission::{
    fields_in_command_text, mcp_prefixed_parts, mcp_server_extraction, mcp_tool_extraction,
    tool_command_text,
};

const PATH_FIELDS: [&str; 5] = ["path", "file_path", "filePath", "filepath", "file"];
const OLD_TEXT_FIELDS: [&str; 4] = ["old_string", "oldString", "old_text", "oldText"];
const NEW_TEXT_FIELDS: [&str; 5] = ["new_string", "newString", "new_text", "newText", "content"];
const PATCH_FIELDS: [&str; 4] = ["patch", "diff", "unified_diff", "patchText"];
const CHANGE_LIST_FIELDS: [&str; 2] = ["changes", "edits"];
const FOLDER_FIELDS: [&str; 4] = ["cwd", "workdir", "working_directory", "directory"];
const QUIET_FIELDS: [&str; 10] = [
    "available_decisions",
    "description",
    "parsed_cmd",
    "proposed_execpolicy_amendment",
    "proposed_network_policy_amendments",
    "reason",
    "shell",
    "timeout",
    "timeout_ms",
    "timeoutMs",
];
const MCP_NAME_FIELDS: [&str; 6] = [
    "server",
    "server_name",
    "serverName",
    "tool",
    "tool_name",
    "toolName",
];

pub(super) struct ToolCallParts<'a> {
    tool_call: &'a Value,
    kind: String,
    raw_input: &'a Value,
}

impl<'a> ToolCallParts<'a> {
    pub(super) fn new(tool_call: &'a Value) -> Self {
        Self {
            tool_call,
            kind: tool_call
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_ascii_lowercase(),
            raw_input: tool_call.get("rawInput").unwrap_or(&Value::Null),
        }
    }

    fn input_text(&self, names: &[&str]) -> Option<&'a str> {
        names
            .iter()
            .find_map(|name| self.raw_input.get(*name))
            .and_then(Value::as_str)
    }

    pub(super) fn explanations(&self) -> Vec<&'a str> {
        let blocks = self
            .tool_call
            .get("content")
            .and_then(Value::as_array)
            .map_or_default(|items| items.iter().filter_map(content_block_text).collect());
        self.input_text(&["description", "reason"])
            .into_iter()
            .chain::<Vec<_>>(blocks)
            .collect()
    }

    fn locations(&self) -> Vec<String> {
        locations(self.tool_call.get("locations").unwrap_or(&Value::Null))
    }

    fn is_command(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "execute" | "shell" | "bash" | "terminal" | "command"
        )
    }
}

fn content_block_text(item: &Value) -> Option<&str> {
    let block = item.get("content").unwrap_or(item);
    (block.get("type").and_then(Value::as_str) == Some("text"))
        .then(|| block.get("text").and_then(Value::as_str))
        .flatten()
}

pub(super) fn tool_call_content(tool_call: &Value, params: &Value) -> Vec<ApprovalContent> {
    let parts = ToolCallParts::new(tool_call);
    if let Some((server, tool)) = mcp_names(&parts, params) {
        return vec![mcp_call(&server, &tool, parts.raw_input)];
    }
    let mut content = main_content(&parts);
    let takes_away = matches!(parts.kind.as_str(), "delete" | "move");
    let shown = content.clone();
    content.extend(
        parts
            .locations()
            .into_iter()
            .map(|path| limited_line(&path))
            .filter(|path| takes_away || !shown.iter().any(|content| is_shown_in(content, path)))
            .map(|path| ApprovalContent::Path {
                action: path_action(&parts.kind),
                path,
            }),
    );
    content.dedup();
    content
}

fn mcp_names(parts: &ToolCallParts<'_>, params: &Value) -> Option<(String, String)> {
    let named_in_request = mcp_server_extraction(parts.tool_call, params)
        .zip(mcp_tool_extraction(parts.tool_call, params));
    let named_in_input = || {
        let server = parts.input_text(&["server"])?;
        let tool = parts.input_text(&["tool"])?;
        Some((server.to_owned(), tool.to_owned()))
    };
    let named_in_title = || {
        ["name", "title"]
            .iter()
            .filter_map(|field| parts.tool_call.get(*field)?.as_str())
            .find_map(mcp_prefixed_parts)
    };
    named_in_request
        .or_else(named_in_input)
        .or_else(named_in_title)
}

fn main_content(parts: &ToolCallParts<'_>) -> Vec<ApprovalContent> {
    if parts.is_command()
        && let Some(command) = tool_command_text(parts.tool_call)
        && !command.trim().is_empty()
    {
        return std::iter::once(command_item(&command, parts.input_text(&FOLDER_FIELDS)))
            .chain(remaining_arguments(
                parts,
                &[&fields_in_command_text(parts.raw_input), &FOLDER_FIELDS],
            ))
            .collect();
    }
    let changes = changed_files(parts);
    if !changes.is_empty() {
        let shown = [
            PATH_FIELDS.as_slice(),
            &OLD_TEXT_FIELDS,
            &NEW_TEXT_FIELDS,
            &PATCH_FIELDS,
            &CHANGE_LIST_FIELDS,
        ];
        return changes
            .into_iter()
            .chain(remaining_arguments(parts, &shown))
            .collect();
    }
    all_arguments(parts).into_iter().collect()
}

fn changed_files(parts: &ToolCallParts<'_>) -> Vec<ApprovalContent> {
    let mut changes = file_changes(parts.tool_call.get("content").unwrap_or(&Value::Null));
    if changes.is_empty() {
        changes = file_changes(parts.raw_input);
    }
    if changes.is_empty() {
        changes.extend(change_from_input(parts));
    }
    let mut shown = Vec::new();
    for change in changes.iter().map(change_item) {
        if !shown.contains(&change) {
            shown.push(change);
        }
    }
    shown
}

fn change_from_input<'a>(parts: &ToolCallParts<'a>) -> Option<FileChange<'a>> {
    let paths = parts
        .input_text(&PATH_FIELDS)
        .into_iter()
        .collect::<Vec<_>>();
    let patch = parts.input_text(&PATCH_FIELDS);
    let new_text = parts.input_text(&NEW_TEXT_FIELDS);
    if patch.is_none() && (paths.is_empty() || new_text.is_none()) {
        return None;
    }
    Some(FileChange {
        paths,
        old_text: parts.input_text(&OLD_TEXT_FIELDS).unwrap_or_default(),
        new_text: new_text.unwrap_or_default(),
        patch: patch.unwrap_or_default(),
    })
}

fn change_item(change: &FileChange<'_>) -> ApprovalContent {
    let lines = if change.patch.is_empty() {
        changed_lines(change.old_text, change.new_text)
    } else {
        change.patch.to_owned()
    };
    ApprovalContent::Change {
        path: limited_line(&change.paths.join(", ")),
        diff: full_text(&lines),
    }
}

fn mcp_call(server: &str, tool: &str, raw_input: &Value) -> ApprovalContent {
    let arguments = match raw_input {
        Value::Object(fields) => {
            let named = fields
                .iter()
                .filter(|(name, value)| {
                    !MCP_NAME_FIELDS.contains(&name.as_str())
                        || value.as_str().is_none_or(|value| {
                            !value.eq_ignore_ascii_case(server) && value != tool
                        })
                })
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect::<Map<_, _>>();
            written_out(&Value::Object(only_nested_object(named)))
        }
        other => written_out(other),
    };
    ApprovalContent::Arguments {
        tool: Some(limited_line(&format!("{server} · {tool}"))),
        arguments: full_text(&arguments),
    }
}

fn all_arguments(parts: &ToolCallParts<'_>) -> Option<ApprovalContent> {
    let places = parts.locations();
    let is_place = |name: &str, value: &Value| {
        PATH_FIELDS.contains(&name)
            && places
                .iter()
                .any(|place| value.as_str() == Some(path_without_line(place)))
    };
    let arguments = match parts.raw_input {
        Value::Object(fields) => written_fields(
            fields
                .iter()
                .filter(|(name, value)| *name != "description" && !is_place(name, value)),
        ),
        other => written_out(other),
    };
    arguments_item(&arguments)
}

fn remaining_arguments(parts: &ToolCallParts<'_>, shown: &[&[&str]]) -> Option<ApprovalContent> {
    let fields = parts.raw_input.as_object()?;
    arguments_item(&written_fields(fields.iter().filter(|(name, value)| {
        let name = name.as_str();
        let already_shown = shown.iter().any(|names| names.contains(&name));
        !already_shown
            && !says_nothing(value)
            && !QUIET_FIELDS.contains(&name)
            && !is_identifier(name)
    })))
}

fn says_nothing(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => true,
        Value::String(text) => text.is_empty(),
        Value::Array(items) => items.is_empty(),
        Value::Object(fields) => fields.is_empty(),
        Value::Bool(true) | Value::Number(_) => false,
    }
}

fn is_identifier(name: &str) -> bool {
    name == "id" || name.ends_with("_id") || name.ends_with("Id")
}

fn arguments_item(arguments: &str) -> Option<ApprovalContent> {
    (!arguments.is_empty()).then(|| ApprovalContent::Arguments {
        tool: None,
        arguments: full_text(arguments),
    })
}

fn is_shown_in(content: &ApprovalContent, path: &str) -> bool {
    let path = path_without_line(path);
    match content {
        ApprovalContent::Command { command, .. } => mentions_path(&command.text, path),
        ApprovalContent::Change { path: changed, .. } => mentions_path(changed, path),
        _ => false,
    }
}

fn path_without_line(path: &str) -> &str {
    without_last_number(without_last_number(path))
}

fn without_last_number(path: &str) -> &str {
    path.rsplit_once(':')
        .filter(|(_, number)| {
            !number.is_empty() && number.chars().all(|digit| digit.is_ascii_digit())
        })
        .map_or(path, |(path, _)| path)
}

fn path_action(kind: &str) -> Option<String> {
    let says_what_happens = matches!(
        kind,
        "delete" | "move" | "read" | "edit" | "write" | "create"
    );
    says_what_happens.then(|| spell_out_hidden_characters(kind))
}
