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
