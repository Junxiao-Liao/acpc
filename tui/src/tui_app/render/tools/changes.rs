use std::time::Duration;

use acpc_protocol::tool_call::FileChange;
use similar::{ChangeTag, TextDiff};

use super::fields::shortened;
use crate::tui_app::state::{ChangedLine, ChangedLineKind, ToolDiff};
use crate::tui_app::text_sanitize::sanitize_terminal_text;

const CONTEXT_LINES: usize = 3;
const LONGEST_COMPARISON: Duration = Duration::from_millis(100);
const PREAMBLE: [&str; 10] = [
    "diff ",
    "index ",
    "--- ",
    "+++ ",
    "*** ",
    "new file ",
    "deleted file ",
    "similarity ",
    "rename ",
    "\\ ",
];

pub(super) fn tool_diff(change: &FileChange<'_>) -> ToolDiff {
    let lines = if change.patch.is_empty() {
        lines_between(change.old_text, change.new_text)
    } else {
        patch_lines(&shortened(change.patch.to_owned()))
    };
    let count = |kind| lines.iter().filter(|line| line.kind == kind).count();
    let mut files = lines
        .iter()
        .filter(|line| line.kind == ChangedLineKind::File)
        .map(|line| line.text.clone());
    let first_file = files.next();
    let several_files = files.next().is_some();
    ToolDiff {
        path: change
            .paths
            .first()
            .map(|path| (*path).to_owned())
            .or(first_file)
            .unwrap_or_default(),
        added: count(ChangedLineKind::Added),
        removed: count(ChangedLineKind::Removed),
        lines: lines
            .into_iter()
            .filter(|line| several_files || line.kind != ChangedLineKind::File)
            .collect(),
    }
}

fn changed_line(kind: ChangedLineKind, text: &str) -> ChangedLine {
    ChangedLine {
        kind,
        text: sanitize_terminal_text(text),
    }
}

fn lines_between(old: &str, new: &str) -> Vec<ChangedLine> {
    let (old, new) = (shortened(old.to_owned()), shortened(new.to_owned()));
    let old: Vec<&str> = old.lines().collect();
    let new: Vec<&str> = new.lines().collect();
    let diff = TextDiff::configure()
        .timeout(LONGEST_COMPARISON)
        .diff_slices(&old, &new);
    let mut lines = Vec::new();
    let mut shown_until = None;
    for group in diff.grouped_ops(CONTEXT_LINES) {
        let start = group.first().map_or(0, |op| op.old_range().start);
        if let Some(end) = shown_until {
            lines.push(ChangedLine {
                kind: ChangedLineKind::Unchanged(start - end),
                text: String::new(),
            });
        }
        shown_until = group.last().map(|op| op.old_range().end);
        lines.extend(
            group
                .iter()
                .flat_map(|op| diff.iter_changes(op))
                .map(|change| {
                    let kind = match change.tag() {
                        ChangeTag::Insert => ChangedLineKind::Added,
                        ChangeTag::Delete => ChangedLineKind::Removed,
                        ChangeTag::Equal => ChangedLineKind::Context,
                    };
                    changed_line(kind, change.value())
                }),
        );
    }
    lines
}

fn patch_lines(patch: &str) -> Vec<ChangedLine> {
    let mut left_in_hunk = (0, 0);
    let mut removed_file = None;
    let mut lines = Vec::new();
    for text in patch.lines() {
        let between_hunks = left_in_hunk == (0, 0);
        if between_hunks && text.starts_with("@@") {
            left_in_hunk = hunk_lengths(text).unwrap_or_default();
            lines.push(changed_line(ChangedLineKind::Hunk, text));
        } else if between_hunks && PREAMBLE.iter().any(|start| text.starts_with(start)) {
            if let Some(path) = text.strip_prefix("--- ") {
                removed_file = Some(file_name(path));
            }
            let path = text
                .strip_prefix("+++ ")
                .map(|path| match file_name(path) {
                    "/dev/null" => removed_file.unwrap_or_default(),
                    path => path,
                })
                .or_else(|| {
                    text.strip_prefix("*** ")
                        .and_then(|rest| rest.split_once(" File: "))
                        .map(|(_, path)| path)
                });
            lines.extend(path.map(|path| changed_line(ChangedLineKind::File, path)));
        } else {
            let (kind, body) = if let Some(added) = text.strip_prefix('+') {
                (ChangedLineKind::Added, added)
            } else if let Some(removed) = text.strip_prefix('-') {
                (ChangedLineKind::Removed, removed)
            } else {
                (
                    ChangedLineKind::Context,
                    text.strip_prefix(' ').unwrap_or(text),
                )
            };
            left_in_hunk = after_line(left_in_hunk, kind);
            lines.push(changed_line(kind, body));
        }
    }
    lines
}

fn after_line((old, new): (usize, usize), kind: ChangedLineKind) -> (usize, usize) {
    let in_old = usize::from(kind != ChangedLineKind::Added);
    let in_new = usize::from(kind != ChangedLineKind::Removed);
    (old.saturating_sub(in_old), new.saturating_sub(in_new))
}

fn hunk_lengths(header: &str) -> Option<(usize, usize)> {
    let mut ranges = header.split_whitespace().skip(1);
    let mut length = |sign| {
        let range = ranges.next()?.strip_prefix(sign)?;
        match range.split_once(',') {
            Some((_, length)) => length.parse().ok(),
            None => Some(1),
        }
    };
    Some((length('-')?, length('+')?))
}

fn file_name(path: &str) -> &str {
    let path = path.split('\t').next().unwrap_or(path).trim();
    path.strip_prefix("a/")
        .or_else(|| path.strip_prefix("b/"))
        .unwrap_or(path)
}
