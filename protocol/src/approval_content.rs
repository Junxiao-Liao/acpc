use serde::{Deserialize, Serialize};

use crate::approvals::PermissionCard;

const SUMMARY_CHARACTERS: usize = 200;
const SUMMARY_ITEMS: usize = 3;
const CUT_MARK: char = '…';

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ApprovalContent {
    Command {
        command: ApprovalText,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
    },
    Change {
        path: String,
        diff: ApprovalText,
    },
    Arguments {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool: Option<String>,
        arguments: ApprovalText,
    },
    Path {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action: Option<String>,
        path: String,
    },
    Text {
        text: ApprovalText,
    },
    More {
        items: usize,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalText {
    pub text: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub omitted_characters: usize,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub end: String,
}

impl ApprovalContent {
    fn repeats(&self, title: &str) -> bool {
        match self {
            Self::Command { command, .. } => same_words(&command.text, title),
            Self::Text { text } => same_words(&text.text, title),
            Self::Change { path, .. } | Self::Path { action: None, path } => path == title,
            Self::Arguments {
                tool: Some(tool), ..
            } => names_tool(title, tool),
            Self::Arguments { .. } | Self::Path { .. } | Self::More { .. } => false,
        }
    }

    fn is_told_by(&self, heading: &str) -> bool {
        match self {
            Self::Path { action, path } => {
                mentions_path(heading, path)
                    && action
                        .as_ref()
                        .is_none_or(|action| heading.to_lowercase().contains(action.as_str()))
            }
            Self::Arguments {
                tool: None,
                arguments,
            } => arguments.omitted_characters == 0 && names_the_address(heading, arguments),
            _ => false,
        }
    }

    fn summary(&self, heading: &str) -> String {
        match self {
            Self::Command { command, .. } => first_line(&command.text),
            Self::Change { path, diff } => {
                let path = (!mentions_path(heading, path)).then(|| path.clone());
                path.into_iter()
                    .chain(changed_line_counts(diff))
                    .collect::<Vec<_>>()
                    .join(" ")
            }
            Self::Arguments {
                tool: Some(tool), ..
            } if !heading.contains(tool.as_str()) => tool.clone(),
            Self::Arguments { arguments, .. } => first_line(&arguments.text),
            Self::Path { action, path } => match action {
                Some(action) => format!("{action} {path}"),
                None => path.clone(),
            },
            Self::Text { text } => first_line(&text.text),
            Self::More { items } => format!("+{items}"),
        }
    }
}

impl PermissionCard {
    pub fn heading(&self) -> Option<&str> {
        let repeated = self
            .content
            .iter()
            .any(|content| content.repeats(&self.title));
        (!repeated).then_some(self.title.as_str())
    }

    pub fn content_beside_heading(&self) -> impl Iterator<Item = &ApprovalContent> {
        let heading = self.heading().unwrap_or_default();
        self.content
            .iter()
            .filter(move |content| !content.is_told_by(heading))
    }

    pub fn summary(&self) -> String {
        let heading = self.heading().unwrap_or_default();
        let effects = self
            .content_beside_heading()
            .filter(|content| !matches!(content, ApprovalContent::Text { .. }))
            .collect::<Vec<_>>();
        let left_out = effects.len().saturating_sub(SUMMARY_ITEMS);
        let summary = std::iter::once(first_line(heading))
            .chain(
                effects
                    .into_iter()
                    .take(SUMMARY_ITEMS)
                    .map(|content| content.summary(heading)),
            )
            .chain((left_out > 0).then(|| format!("+{left_out}")))
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        if summary.is_empty() {
            first_line(&self.title)
        } else {
            summary
        }
    }
}

pub fn mentions_path(text: &str, path: &str) -> bool {
    let belongs_to_a_path =
        |character: char| character.is_alphanumeric() || "._-/\\".contains(character);
    !path.is_empty()
        && text.match_indices(path).any(|(start, _)| {
            let before = text[..start].chars().next_back();
            let after = text[start + path.len()..].chars().next();
            !before.into_iter().chain(after).any(belongs_to_a_path)
        })
}

pub fn mentions_path_or_shortened(text: &str, path: &str) -> bool {
    if mentions_path(text, path) {
        return true;
    }
    let normalized = normalize_slashes(path);
    if !normalized.contains('/') {
        return false;
    }
    let mut candidates = text
        .split_whitespace()
        .chain(text.split_once(' ').map(|(_, rest)| rest.trim()));
    candidates.any(|raw| token_matches_path(trim_wrapping_punctuation(raw), &normalized))
}

fn normalize_slashes(value: &str) -> String {
    value.replace('\\', "/")
}

fn trim_wrapping_punctuation(token: &str) -> &str {
    let trimmed = token.trim_matches(|ch: char| "`'\"()[],;:!?".contains(ch));
    if let Some(without_dot) = trimmed.strip_suffix('.')
        && !without_dot.ends_with(['.', '/'])
    {
        return without_dot;
    }
    trimmed
}

fn strip_relative_prefix(path: &str) -> &str {
    let mut rest = path.strip_prefix("~/").unwrap_or(path);
    loop {
        if let Some(next) = rest.strip_prefix("./") {
            rest = next;
        } else if let Some(next) = rest.strip_prefix("../") {
            rest = next;
        } else {
            return rest;
        }
    }
}

fn split_ellipsis(token: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut rest = token;
    loop {
        let next_unicode = rest.find(CUT_MARK).map(|idx| (idx, CUT_MARK.len_utf8()));
        let next_ascii = rest.find("...").map(|idx| (idx, 3));
        let next = match (next_unicode, next_ascii) {
            (Some(a), Some(b)) => Some(if a.0 <= b.0 { a } else { b }),
            (a, b) => a.or(b),
        };
        let Some((idx, len)) = next else {
            parts.push(rest);
            return parts;
        };
        parts.push(&rest[..idx]);
        rest = &rest[idx + len..];
    }
}

fn token_matches_path(token: &str, normalized_path: &str) -> bool {
    let normalized = normalize_slashes(token);
    if normalized.is_empty() {
        return false;
    }
    if !normalized.contains(CUT_MARK) && !normalized.contains("...") {
        let stripped = strip_relative_prefix(&normalized);
        if stripped.is_empty() || matches!(stripped, "." | "..") {
            return false;
        }
        return normalized_path == stripped || normalized_path.ends_with(&format!("/{stripped}"));
    }
    let pieces = split_ellipsis(&normalized);
    let starts_with_ellipsis = pieces.first().is_some_and(|piece| piece.is_empty());
    let ends_with_ellipsis = pieces.last().is_some_and(|piece| piece.is_empty());
    let parts: Vec<&str> = pieces
        .into_iter()
        .filter(|piece| !piece.is_empty())
        .collect();
    if parts.is_empty() {
        return false;
    }
    let total_chars: usize = parts.iter().map(|part| part.chars().count()).sum();
    let Some((&first_part, rest_parts)) = parts.split_first() else {
        return false;
    };
    if rest_parts.is_empty() {
        if starts_with_ellipsis && !ends_with_ellipsis {
            let trimmed = first_part.strip_prefix('/').unwrap_or(first_part);
            if first_part.starts_with('/') {
                return normalized_path.ends_with(first_part);
            }
            return normalized_path == trimmed
                || normalized_path.ends_with(&format!("/{trimmed}"))
                || (trimmed.chars().count() >= 4 && normalized_path.ends_with(trimmed));
        }
        if !starts_with_ellipsis && ends_with_ellipsis {
            let prefix = strip_relative_prefix(first_part);
            return !prefix.is_empty()
                && (prefix.chars().count() >= 4 || prefix.contains('/'))
                && find_at_boundary(normalized_path, prefix, 0).is_some();
        }
        return false;
    }
    let first = if starts_with_ellipsis {
        first_part
    } else {
        strip_relative_prefix(first_part)
    };
    if first.is_empty() || (total_chars < 4 && !normalized.contains('/')) {
        return false;
    }
    let mut cursor = if starts_with_ellipsis {
        let Some(pos) = normalized_path.find(first) else {
            return false;
        };
        pos + first.len()
    } else {
        let Some(pos) = find_at_boundary(normalized_path, first, 0) else {
            return false;
        };
        pos + first.len()
    };
    let mut prev_ended_slash = first.ends_with('/');
    let (middle, last_part) = if ends_with_ellipsis {
        (rest_parts, None)
    } else {
        let Some((&last, middle)) = rest_parts.split_last() else {
            return false;
        };
        (middle, Some(last))
    };
    for &part in middle {
        let search_from =
            cursor.saturating_sub(usize::from(prev_ended_slash && part.starts_with('/')));
        let Some(rel) = normalized_path
            .get(search_from..)
            .and_then(|tail| tail.find(part))
        else {
            return false;
        };
        cursor = search_from + rel + part.len();
        prev_ended_slash = part.ends_with('/');
    }
    let Some(last) = last_part else {
        return true;
    };
    let min_start = cursor.saturating_sub(usize::from(prev_ended_slash && last.starts_with('/')));
    normalized_path
        .len()
        .checked_sub(last.len())
        .is_some_and(|start| start >= min_start && normalized_path.ends_with(last))
}

fn find_at_boundary(haystack: &str, needle: &str, from: usize) -> Option<usize> {
    let mut offset = from;
    while let Some(rel) = haystack.get(offset..).and_then(|tail| tail.find(needle)) {
        let pos = offset + rel;
        if pos == 0 || haystack.get(..pos).is_some_and(|head| head.ends_with('/')) {
            return Some(pos);
        }
        offset = pos + 1;
    }
    None
}

fn names_the_address(heading: &str, arguments: &ApprovalText) -> bool {
    arguments
        .text
        .strip_prefix("url: ")
        .is_some_and(|address| mentions_path(heading, address.trim()))
}

fn same_words(text: &str, title: &str) -> bool {
    let title = title.trim_matches(|character: char| character == '`' || character.is_whitespace());
    let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    match title.strip_suffix(CUT_MARK) {
        Some(start) => words(text).starts_with(&words(start)),
        None => words(text) == words(title),
    }
}

fn names_tool(title: &str, tool: &str) -> bool {
    let words = |name: &str| {
        name.split(|character: char| !character.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect::<Vec<_>>()
    };
    let title_words = words(title);
    let title_words = title_words
        .strip_prefix(&["mcp".to_owned()])
        .unwrap_or(&title_words);
    title_words == words(tool)
}

fn first_line(text: &str) -> String {
    let text = text.trim();
    let line = text.lines().next().unwrap_or_default();
    let shown = line.chars().take(SUMMARY_CHARACTERS).collect::<String>();
    if shown.len() < text.len() {
        format!("{} {CUT_MARK}", shown.trim_end())
    } else {
        shown
    }
}

fn changed_line_counts(diff: &ApprovalText) -> Option<String> {
    let count = |mark: char, file_header: &str| {
        diff.text
            .lines()
            .chain(diff.end.lines())
            .filter(|line| line.starts_with(mark) && !line.starts_with(file_header))
            .count()
    };
    let added = count('+', "+++ ");
    let removed = count('-', "--- ");
    (added + removed > 0).then(|| format!("+{added} -{removed}"))
}

fn is_zero(value: &usize) -> bool {
    *value == 0
}
