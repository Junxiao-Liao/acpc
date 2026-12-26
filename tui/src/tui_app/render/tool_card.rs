use acpc_protocol::approval_content::mentions_path;
use acpc_protocol::hidden_characters::spell_out_hidden_characters;
use ratatui::style::{Modifier, Style};
use ratatui::text::Span;
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use super::transcript_blocks::{faint_style, gutter_line};
use super::transcript_live::{concise_detail_indices, diff_detail_lines};
use crate::strings::app;
use crate::tui_app::markdown::{WrappedRow, wrap_words};
use crate::tui_app::selection::RenderedLine;
use crate::tui_app::state::{ToolDiff, TranscriptItem};
use crate::tui_app::text_sanitize::{sanitize_single_line, sanitize_terminal_text};
use crate::tui_app::theme::{
    accent_style, err_color, ok_color, text_muted_color, text_muted_style, tool_color, warn_color,
};
use crate::tui_app::transcript_folds::line_count_label;

const SUFFIX_GAP: usize = 2;

#[derive(Default)]
pub(super) struct ToolDisplay<'a> {
    pub(super) actor: Option<&'a str>,
    pub(super) focused: bool,
    pub(super) expanded: bool,
    pub(super) collapsible: bool,
}

struct ToolCard<'a> {
    call_id: &'a str,
    status: &'a str,
    heading: String,
    status_label: String,
    input: Option<&'a str>,
    output: &'a str,
    diffs: &'a [ToolDiff],
    display: ToolDisplay<'a>,
}

pub(crate) fn complete_tool_lines(item: &TranscriptItem, wrap_width: usize) -> Vec<RenderedLine> {
    let display = ToolDisplay {
        expanded: true,
        ..ToolDisplay::default()
    };
    tool_lines(item, display, wrap_width)
}

pub(super) fn tool_lines(
    item: &TranscriptItem,
    display: ToolDisplay<'_>,
    wrap_width: usize,
) -> Vec<RenderedLine> {
    let TranscriptItem::Tool {
        call_id,
        title,
        status,
        input,
        output,
        exit_code,
        command,
        target,
        locations,
        diffs,
        ..
    } = item
    else {
        return Vec::new();
    };
    let heading = tool_heading(title, command.as_deref(), target.as_deref(), locations);
    let input = input
        .as_deref()
        .filter(|input| !input.trim().is_empty() && !heading_tells_input(&heading, input));
    let card = ToolCard {
        call_id,
        status,
        heading,
        status_label: match exit_code {
            Some(code) => t!(app::EXIT_CODE, code = code).into_owned(),
            None => tool_status_label(status),
        },
        input,
        output,
        diffs,
        display,
    };
    tool_card_lines(&card, wrap_width)
}

fn tool_status_label(status: &str) -> String {
    match status {
        "completed" | "done" | "ok" => String::new(),
        "in_progress" => t!(app::WORKER_STATUS_RUNNING).into_owned(),
        "pending" => t!(app::WORKER_STATUS_WAITING).into_owned(),
        _ => status.to_owned(),
    }
}

fn heading_tells_input(heading: &str, input: &str) -> bool {
    let shown_exactly = |text: &str| {
        let text = text.trim();
        !text.is_empty() && (heading.contains(text) || mentions_path(heading, text))
    };
    match serde_json::from_str::<serde_json::Value>(input) {
        Ok(serde_json::Value::Object(fields)) => fields.values().all(|value| match value {
            serde_json::Value::String(text) => shown_exactly(text),
            _ => false,
        }),
        _ => shown_exactly(input),
    }
}

fn tool_card_lines(card: &ToolCard<'_>, wrap_width: usize) -> Vec<RenderedLine> {
    let mut lines = tool_header_lines(card, wrap_width);
    let details = tool_detail_lines(card);
    let detail_width = wrap_width.saturating_sub(4).max(8);
    if card.display.expanded {
        for detail in &details {
            lines.extend(wrapped_detail_lines(detail, detail_width));
        }
        if details.len() > 5 && card.display.collapsible {
            let label = t!(app::TOOL_FEWER_LINES).into_owned();
            lines.push(tool_disclosure_line(card, "  ▾ ", label));
        }
        return lines;
    }
    if let Some(input) = card.input {
        let size = line_count_label(input.lines().count());
        let label = t!(app::TOOL_INPUT, lines = size).into_owned();
        lines.push(tool_disclosure_line(card, "  ▸ ", label));
    }
    let mut next_index = 0;
    for index in concise_detail_indices(&details, card.status) {
        lines.extend(hidden_lines(card, index - next_index));
        if let Some(detail) = details.get(index) {
            lines.extend(wrapped_detail_lines(detail, detail_width));
        }
        next_index = index + 1;
    }
    lines.extend(hidden_lines(card, details.len() - next_index));
    lines
}

fn hidden_lines(card: &ToolCard<'_>, count: usize) -> Option<RenderedLine> {
    (count > 0).then(|| {
        let label = if count == 1 {
            t!(app::TOOL_ONE_MORE_LINE).into_owned()
        } else {
            t!(app::TOOL_MORE_LINES, count = count).into_owned()
        };
        tool_disclosure_line(card, "  ▸ ", label)
    })
}

fn tool_disclosure_line(card: &ToolCard<'_>, gutter: &'static str, label: String) -> RenderedLine {
    gutter_line(gutter, Span::styled(label, faint_style()), None).with_tool_card_key(card.call_id)
}

fn wrapped_detail_lines(detail: &ToolLine, width: usize) -> impl Iterator<Item = RenderedLine> {
    let style = match detail.kind {
        ToolLineKind::Input | ToolLineKind::DiffMeta => faint_style(),
        ToolLineKind::Output => text_muted_style(),
        ToolLineKind::DiffAdd => Style::default().fg(ok_color()),
        ToolLineKind::DiffRemove => Style::default().fg(err_color()),
    };
    wrap_words(&detail.text, width).into_iter().map(move |row| {
        gutter_line(
            "  │ ",
            Span::styled(row.text, style),
            row.join_with_previous,
        )
    })
}

#[derive(Clone, Copy)]
pub(super) enum ToolLineKind {
    Input,
    Output,
    DiffMeta,
    DiffAdd,
    DiffRemove,
}

pub(super) struct ToolLine {
    pub(super) text: String,
    pub(super) kind: ToolLineKind,
}

fn tool_heading(
    title: &str,
    command: Option<&str>,
    target: Option<&str>,
    locations: &[String],
) -> String {
    if let Some(command) = command.filter(|command| !command.trim().is_empty()) {
        return format!("$ {}", spell_out_hidden_characters(command));
    }
    let clean_title = sanitize_single_line(title);
    let subject = target
        .into_iter()
        .chain(locations.first().map(String::as_str))
        .map(sanitize_single_line)
        .find(|subject| !subject.is_empty());
    match subject {
        Some(subject) if !names_subject(&clean_title, &subject) => {
            format!("{clean_title} {subject}")
        }
        _ => clean_title,
    }
}

fn names_subject(title: &str, subject: &str) -> bool {
    let file_name = subject.rsplit(['/', '\\']).next().unwrap_or(subject);
    mentions_path(title, subject) || (file_name != subject && mentions_path(title, file_name))
}

fn tool_header_lines(card: &ToolCard<'_>, wrap_width: usize) -> Vec<RenderedLine> {
    let (glyph, color) = match card.status {
        "completed" | "done" | "ok" => ("✓", ok_color()),
        "failed" | "error" => ("×", err_color()),
        "cancelled" => ("⊘", warn_color()),
        "waiting" | "pending" | "queued" | "paused" => ("◌", text_muted_color()),
        _ => ("●", tool_color()),
    };
    let suffix = [Some(card.status_label.as_str()), card.display.actor]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let display_style = if card.display.focused {
        accent_style().add_modifier(Modifier::BOLD)
    } else {
        text_muted_style()
    };
    let body_width = wrap_width.saturating_sub(4).max(8);
    let mut rows = card
        .heading
        .lines()
        .chain(card.heading.is_empty().then_some(""))
        .flat_map(|line| wrap_words(line, body_width))
        .collect::<Vec<_>>();
    let last_width = rows.last().map_or(0, |row| row.text.width());
    let suffix = if suffix.is_empty() {
        suffix
    } else if last_width + SUFFIX_GAP + suffix.width() <= body_width {
        format!("{}{suffix}", " ".repeat(SUFFIX_GAP))
    } else {
        rows.push(WrappedRow::default());
        suffix
    };
    let last = rows.len().saturating_sub(1);
    rows.into_iter()
        .enumerate()
        .map(|(index, row)| {
            let mark = if index == 0 {
                Span::styled(format!("  {glyph} "), Style::default().fg(color))
            } else {
                Span::raw("    ")
            };
            let mut spans = vec![mark, Span::styled(row.text, display_style)];
            if index == last {
                spans.push(Span::styled(suffix.clone(), faint_style()));
            }
            RenderedLine::from_styled_spans(4, spans, row.join_with_previous)
                .with_tool_card_key(card.call_id)
        })
        .collect()
}

fn tool_detail_lines(card: &ToolCard<'_>) -> Vec<ToolLine> {
    let mut lines = Vec::new();
    if card.display.expanded
        && let Some(input) = card.input
    {
        lines.extend(input.lines().map(|line| ToolLine {
            text: sanitize_terminal_text(line),
            kind: ToolLineKind::Input,
        }));
    }
    lines.extend(
        sanitize_terminal_text(card.output)
            .lines()
            .map(|line| ToolLine {
                text: line.to_owned(),
                kind: ToolLineKind::Output,
            }),
    );
    lines.extend(card.diffs.iter().flat_map(diff_detail_lines));
    while lines.last().is_some_and(|line| line.text.trim().is_empty()) {
        lines.pop();
    }
    lines
}
