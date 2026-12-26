mod always_scope;
mod arguments;
mod changed_lines;
mod size_limit;
mod tool_call_content;

use acpc_protocol::approval_content::{ApprovalContent, ApprovalText};
use acpc_protocol::hidden_characters::spell_out_hidden_characters;
use acpc_protocol::negotiation::Version;
use serde_json::Value;

pub(super) use always_scope::always_applies_to;
use size_limit::{limited_content, limited_line};
use tool_call_content::{ToolCallParts, tool_call_content};

const TITLE_CHARACTERS: usize = 200;

pub(super) fn approval_title(raw_title: &str) -> String {
    let title = raw_title.trim();
    let first_line = title.lines().next().unwrap_or_default();
    let shown = visible_line(first_line)
        .chars()
        .take(TITLE_CHARACTERS)
        .collect::<String>();
    if first_line.len() < title.len() || first_line.chars().count() > TITLE_CHARACTERS {
        format!("{}…", shown.trim_end())
    } else {
        shown
    }
}

pub(super) fn approval_content(
    params: &Value,
    tool_call: Option<&Value>,
    version: Version,
    raw_title: &str,
) -> Vec<ApprovalContent> {
    let effects = match command_subject(params, version) {
        Some((command, cwd)) => vec![command_item(command, cwd)],
        None => tool_call.map_or_default(|tool_call| tool_call_content(tool_call, params)),
    };
    let explanations = params
        .get("description")
        .and_then(Value::as_str)
        .into_iter()
        .chain(tool_call.map_or_default(|tool_call| ToolCallParts::new(tool_call).explanations()))
        .filter(|text| !is_named(text, raw_title, &effects))
        .map(text_item);
    let whole_title = (approval_title(raw_title) != visible_line(raw_title.trim())
        && !is_named(raw_title, "", &effects))
    .then(|| text_item(raw_title));
    let mut content = whole_title
        .into_iter()
        .chain(effects.iter().cloned())
        .collect::<Vec<_>>();
    for explanation in explanations {
        if !content.contains(&explanation) {
            content.push(explanation);
        }
    }
    limited_content(content)
}

fn command_subject(params: &Value, version: Version) -> Option<(&str, Option<&str>)> {
    let subject = params.get("subject").filter(|_| version == Version::V2)?;
    let is_command = subject.get("type").and_then(Value::as_str) == Some("command");
    let command = subject.get("command").and_then(Value::as_str)?;
    (is_command && !command.trim().is_empty())
        .then(|| (command, subject.get("cwd").and_then(Value::as_str)))
}

fn command_item(command: &str, cwd: Option<&str>) -> ApprovalContent {
    ApprovalContent::Command {
        command: full_text(command),
        cwd: cwd.map(limited_line),
    }
}

fn text_item(text: &str) -> ApprovalContent {
    ApprovalContent::Text {
        text: full_text(text),
    }
}

fn full_text(text: &str) -> ApprovalText {
    ApprovalText {
        text: spell_out_hidden_characters(text.trim_end_matches(['\r', '\n'])),
        ..ApprovalText::default()
    }
}

fn visible_line(text: &str) -> String {
    spell_out_hidden_characters(text).replace('\n', "\\n")
}

fn is_named(text: &str, title: &str, effects: &[ApprovalContent]) -> bool {
    let text = text.trim();
    text.is_empty()
        || text == title.trim()
        || effects.iter().any(|effect| match effect {
            ApprovalContent::Command { command, .. } => {
                command.text.trim() == spell_out_hidden_characters(text.trim_matches('`')).trim()
            }
            _ => false,
        })
}
