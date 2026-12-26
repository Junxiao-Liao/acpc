use std::path::Path;

use acpc_protocol::approval_content::{ApprovalContent, ApprovalText, mentions_path};
use acpc_protocol::approvals::PermissionCard;
use rust_i18n::t;

use crate::strings::approvals;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ApprovalLineKind {
    Heading,
    Command,
    Place,
    Added,
    Removed,
    Unchanged,
    Argument,
    Explanation,
    LeftOut,
}

pub(crate) struct ApprovalLine {
    pub kind: ApprovalLineKind,
    pub text: String,
}

impl ApprovalLine {
    fn new(kind: ApprovalLineKind, text: impl Into<String>) -> Self {
        Self {
            kind,
            text: text.into(),
        }
    }
}

pub(crate) fn approval_lines(card: &PermissionCard, session_cwd: &Path) -> Vec<ApprovalLine> {
    let heading = card.heading();
    let changed_files = card
        .content
        .iter()
        .filter(|content| matches!(content, ApprovalContent::Change { .. }))
        .count();
    let heading_names_the_file = |path: &str| {
        changed_files == 1 && heading.is_some_and(|heading| mentions_path(heading, path))
    };
    heading
        .map(|heading| ApprovalLine::new(ApprovalLineKind::Heading, heading))
        .into_iter()
        .chain(
            card.content_beside_heading()
                .flat_map(|content| match content {
                    ApprovalContent::Change { path, diff } if heading_names_the_file(path) => {
                        changed_lines(diff)
                    }
                    _ => content_lines(content, session_cwd),
                }),
        )
        .collect()
}

fn content_lines(content: &ApprovalContent, session_cwd: &Path) -> Vec<ApprovalLine> {
    match content {
        ApprovalContent::Command { command, cwd } => {
            let mut marks = std::iter::once("$ ").chain(std::iter::repeat("  "));
            text_lines(command, |line| {
                let mark = marks.next().unwrap_or_default();
                ApprovalLine::new(ApprovalLineKind::Command, format!("{mark}{line}"))
            })
            .chain(
                cwd.iter()
                    .filter(|cwd| Path::new(cwd.as_str()) != session_cwd)
                    .map(|cwd| {
                        ApprovalLine::new(
                            ApprovalLineKind::Place,
                            t!(approvals::IN_FOLDER, folder = cwd),
                        )
                    }),
            )
            .collect()
        }
        ApprovalContent::Change { path, diff } => (!path.is_empty())
            .then(|| ApprovalLine::new(ApprovalLineKind::Place, path))
            .into_iter()
            .chain(changed_lines(diff))
            .collect(),
        ApprovalContent::Arguments { tool, arguments } => tool
            .iter()
            .map(|tool| ApprovalLine::new(ApprovalLineKind::Place, tool))
            .chain(
                text_lines(arguments, |line| {
                    ApprovalLine::new(ApprovalLineKind::Argument, line)
                })
                .filter(|line| !line.text.is_empty()),
            )
            .collect(),
        ApprovalContent::Path { action, path } => {
            let text = match action {
                Some(action) => format!("{action} {path}"),
                None => path.clone(),
            };
            vec![ApprovalLine::new(ApprovalLineKind::Place, text)]
        }
        ApprovalContent::Text { text } => text_lines(text, |line| {
            ApprovalLine::new(ApprovalLineKind::Explanation, line)
        })
        .collect(),
        ApprovalContent::More { items } => vec![ApprovalLine::new(
            ApprovalLineKind::LeftOut,
            t!(approvals::MORE_ITEMS, count = items),
        )],
    }
}

fn text_lines<'a>(
    text: &'a ApprovalText,
    mut line: impl FnMut(&'a str) -> ApprovalLine + 'a,
) -> impl Iterator<Item = ApprovalLine> + 'a {
    let left_out = (text.omitted_characters > 0).then(|| {
        ApprovalLine::new(
            ApprovalLineKind::LeftOut,
            t!(approvals::MORE_CHARACTERS, count = text.omitted_characters),
        )
    });
    let end = (!text.end.is_empty()).then(|| text.end.split('\n'));
    let start = text.text.split('\n').map(&mut line).collect::<Vec<_>>();
    let end = end.into_iter().flatten().map(line).collect::<Vec<_>>();
    start.into_iter().chain(left_out).chain(end)
}

fn changed_lines(diff: &ApprovalText) -> Vec<ApprovalLine> {
    text_lines(diff, changed_line)
        .filter(|line| !line.text.is_empty())
        .collect()
}

fn changed_line(line: &str) -> ApprovalLine {
    let is_header = ["+++ ", "--- "].iter().any(|mark| line.starts_with(mark));
    let kind = if is_header {
        ApprovalLineKind::Unchanged
    } else if line.starts_with('+') {
        ApprovalLineKind::Added
    } else if line.starts_with('-') {
        ApprovalLineKind::Removed
    } else {
        ApprovalLineKind::Unchanged
    };
    ApprovalLine::new(kind, line)
}
