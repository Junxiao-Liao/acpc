use acpc_protocol::approval_content::{ApprovalContent, ApprovalText};

use super::visible_line;

const TEXT_CHARACTERS: usize = 131_072;
const ALL_CHARACTERS: usize = 262_144;
const LINE_CHARACTERS: usize = 16_384;
const ITEMS: usize = 200;

pub(super) fn limited_line(text: &str) -> String {
    let line = visible_line(text);
    if line.chars().count() <= LINE_CHARACTERS {
        return line;
    }
    let start = line.chars().take(LINE_CHARACTERS).collect::<String>();
    format!("{start}…")
}

pub(super) fn limited_content(content: Vec<ApprovalContent>) -> Vec<ApprovalContent> {
    let left_out = content.len().saturating_sub(ITEMS);
    let mut remaining = ALL_CHARACTERS;
    content
        .into_iter()
        .take(ITEMS)
        .map(|item| limited_item(item, &mut remaining))
        .chain((left_out > 0).then_some(ApprovalContent::More { items: left_out }))
        .collect()
}

fn limited_item(item: ApprovalContent, remaining: &mut usize) -> ApprovalContent {
    let mut limit = |text: ApprovalText| {
        let limited = limited_text(text.text, TEXT_CHARACTERS.min(*remaining));
        let kept = limited.text.chars().count() + limited.end.chars().count();
        *remaining = remaining.saturating_sub(kept);
        limited
    };
    match item {
        ApprovalContent::Command { command, cwd } => ApprovalContent::Command {
            command: limit(command),
            cwd,
        },
        ApprovalContent::Change { path, diff } => ApprovalContent::Change {
            path,
            diff: limit(diff),
        },
        ApprovalContent::Arguments { tool, arguments } => ApprovalContent::Arguments {
            tool,
            arguments: limit(arguments),
        },
        ApprovalContent::Text { text } => ApprovalContent::Text { text: limit(text) },
        unlimited @ (ApprovalContent::Path { .. } | ApprovalContent::More { .. }) => unlimited,
    }
}

fn limited_text(text: String, limit: usize) -> ApprovalText {
    let characters = text.chars().count();
    if characters <= limit {
        return ApprovalText {
            text,
            ..ApprovalText::default()
        };
    }
    let half = limit / 2;
    let start = text.chars().take(half).collect::<String>();
    let end = text.chars().skip(characters - half).collect::<String>();
    let start = start
        .rfind('\n')
        .filter(|line_end| *line_end > start.len() / 2)
        .map_or(start.as_str(), |line_end| &start[..line_end]);
    let end = end
        .find('\n')
        .filter(|line_end| *line_end < end.len() / 2)
        .map_or(end.as_str(), |line_end| &end[line_end + 1..]);
    ApprovalText {
        text: start.to_owned(),
        omitted_characters: characters - start.chars().count() - end.chars().count(),
        end: end.to_owned(),
    }
}
