use std::path::Path;

use acpc_protocol::approval_content::{mentions_path, mentions_path_or_shortened};
use acpc_protocol::hidden_characters::spell_out_hidden_characters;
use unicode_width::UnicodeWidthStr;

use crate::tui_app::render::truncate_width;
use crate::tui_app::state::ToolCall;
use crate::tui_app::text_sanitize::sanitize_single_line;

const CUT: &str = "…";
const POSIX_SHELLS: [&str; 5] = ["sh", "bash", "zsh", "dash", "ash"];
const POWERSHELLS: [&str; 2] = ["pwsh", "powershell"];

pub(super) enum ToolHeading {
    Command(String),
    Title(String),
}

impl ToolHeading {
    pub(super) fn of(call: &ToolCall) -> Self {
        let command = call.command.as_deref();
        match command.filter(|command| !command.trim().is_empty()) {
            Some(command) => Self::Command(command.trim().to_owned()),
            None => Self::Title(title_with_subject(call)),
        }
    }

    pub(super) fn whole(&self) -> String {
        match self {
            Self::Command(command) => format!("$ {}", spell_out_hidden_characters(command)),
            Self::Title(title) => title.clone(),
        }
    }

    pub(super) fn in_one_row(&self, width: usize) -> String {
        match self {
            Self::Command(command) => {
                let (line, more) = first_meaningful_line(without_shell(command));
                let line = format!("$ {}", spell_out_hidden_characters(line));
                let wanted = if more { format!("{line} {CUT}") } else { line };
                truncate_width(&wanted, width)
            }
            Self::Title(title) if ends_with_path(title) => without_middle(title, width),
            Self::Title(title) => truncate_width(title, width),
        }
    }
}

fn title_with_subject(call: &ToolCall) -> String {
    let title = sanitize_single_line(&call.title);
    let subject = call
        .target
        .iter()
        .chain(call.locations.first())
        .map(|subject| sanitize_single_line(subject))
        .find(|subject| !subject.is_empty());
    match subject {
        Some(subject) if !names_subject(&title, &subject) => format!("{title} {subject}"),
        _ => title,
    }
}

fn names_subject(title: &str, subject: &str) -> bool {
    let file_name = subject.rsplit(['/', '\\']).next().unwrap_or(subject);
    mentions_path_or_shortened(title, subject)
        || (file_name != subject && mentions_path(title, file_name))
}

fn first_meaningful_line(script: &str) -> (&str, bool) {
    let lines: Vec<&str> = script
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let says_something = |line: &&&str| !line.starts_with('#') && !line.starts_with("set -");
    let shown = lines.iter().find(says_something).or_else(|| lines.first());
    (shown.copied().unwrap_or_default(), lines.len() > 1)
}

fn without_shell(command: &str) -> &str {
    let (program, arguments) = next_word(command);
    script_flag(program)
        .and_then(|is_script_flag| script_after(arguments, is_script_flag))
        .and_then(unquoted)
        .unwrap_or(command)
}

fn script_flag(program: &str) -> Option<fn(&str) -> bool> {
    let name = Path::new(program.rsplit('\\').next().unwrap_or(program))
        .file_name()?
        .to_str()?
        .to_ascii_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    if POSIX_SHELLS.contains(&name) {
        Some(|flag| !flag.starts_with("--") && flag.starts_with('-') && flag.ends_with('c'))
    } else if POWERSHELLS.contains(&name) {
        Some(|flag| ["-command", "-c"].contains(&flag.to_ascii_lowercase().as_str()))
    } else if name == "cmd" {
        Some(|flag| flag.eq_ignore_ascii_case("/c"))
    } else {
        None
    }
}

fn script_after(arguments: &str, is_script_flag: fn(&str) -> bool) -> Option<&str> {
    let (flag, rest) = next_word(arguments);
    if is_script_flag(flag) {
        return Some(rest).filter(|script| !script.is_empty());
    }
    flag.starts_with(['-', '/'])
        .then(|| script_after(rest, is_script_flag))
        .flatten()
}

fn next_word(text: &str) -> (&str, &str) {
    let text = text.trim_start();
    text.split_once(char::is_whitespace)
        .map_or((text, ""), |(word, rest)| (word, rest.trim()))
}

fn unquoted(script: &str) -> Option<&str> {
    let Some(quote) = script.chars().next().filter(|first| "'\"".contains(*first)) else {
        return Some(script);
    };
    script
        .strip_prefix(quote)?
        .strip_suffix(quote)
        .filter(|inner| !inner.contains(quote))
}

fn ends_with_path(title: &str) -> bool {
    let last_word = title.split_whitespace().next_back();
    last_word.is_some_and(|word| word.contains(['/', '\\']))
}

fn without_middle(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_owned();
    }
    let end_width = width.saturating_sub(1) * 2 / 3;
    let end_start = text
        .char_indices()
        .map(|(index, _)| index)
        .find(|index| text[*index..].width() <= end_width)
        .unwrap_or(text.len());
    let end = &text[end_start..];
    let start = truncate_width(text, width.saturating_sub(end.width()));
    format!("{start}{end}")
}
