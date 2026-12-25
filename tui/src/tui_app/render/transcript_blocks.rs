use std::borrow::Cow;

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use super::transcript_live::{concise_detail_indices, diff_detail_lines};
use crate::strings::app;
use crate::tui_app::markdown::{render_markdown_wrapped, wrap_source_plain, wrap_words};
use crate::tui_app::selection::RenderedLine;
use crate::tui_app::state::{FocusedTranscriptItem, ToolDiff, TranscriptItem, TuiState};
use crate::tui_app::text_sanitize::{sanitize_single_line, sanitize_terminal_text};
use crate::tui_app::theme::{
    accent_style, err_color, ok_color, text_faint_color, text_muted_color, text_muted_style,
    tool_color, user_color, warn_color,
};

pub(crate) fn wrap_block(
    item: &TranscriptItem,
    wrap_width: usize,
    state: &TuiState,
) -> (Vec<RenderedLine>, Vec<String>) {
    match item {
        TranscriptItem::User(text) => (user_lines(text, wrap_width), Vec::new()),
        TranscriptItem::Thought { text, actor } => {
            let actor = orchestrated_actor(state, actor.as_deref());
            (thought_lines(text, actor, wrap_width), Vec::new())
        }
        TranscriptItem::Assistant { text, actor } => {
            assistant_lines(text, actor.as_deref(), wrap_width)
        }
        TranscriptItem::Tool { call_id, actor, .. } => {
            let full_detail = state.streaming.full_detail;
            let lines = complete_tool_card(item).map_or_default(|card| {
                let card = ToolCard {
                    actor: orchestrated_actor(state, actor.as_deref()),
                    focused: matches!(
                        &state.streaming.focused_transcript_item,
                        Some(FocusedTranscriptItem::ToolCard(id)) if id == call_id
                    ),
                    expanded: full_detail || state.streaming.expanded_tool_cards.contains(call_id),
                    collapsible: !full_detail,
                    ..card
                };
                tool_card_lines(&card, wrap_width)
            });
            (lines, Vec::new())
        }
        TranscriptItem::WorkerAnchor(_) | TranscriptItem::Research(_) => (Vec::new(), Vec::new()),
        TranscriptItem::System(text) => (system_lines(text, wrap_width), Vec::new()),
    }
}

pub(crate) fn complete_tool_lines(item: &TranscriptItem, wrap_width: usize) -> Vec<RenderedLine> {
    complete_tool_card(item).map_or_default(|card| tool_card_lines(&card, wrap_width))
}

fn complete_tool_card(item: &TranscriptItem) -> Option<ToolCard<'_>> {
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
        return None;
    };
    Some(ToolCard {
        call_id,
        status,
        display: tool_display_text(title, command.as_deref(), target.as_deref(), locations),
        status_label: match exit_code {
            Some(code) => t!(app::EXIT_CODE, code = code).into_owned(),
            None => status.clone(),
        },
        actor: None,
        input: input.as_deref().filter(|input| !input.trim().is_empty()),
        output,
        diffs,
        focused: false,
        expanded: true,
        collapsible: false,
    })
}

fn orchestrated_actor<'a>(state: &TuiState, actor: Option<&'a str>) -> Option<&'a str> {
    actor.filter(|actor| state.session.orchestration.is_some() && !actor.is_empty())
}

fn faint_style() -> Style {
    Style::default().fg(text_faint_color())
}

fn gutter_line(
    gutter: impl Into<Cow<'static, str>>,
    content: Span<'static>,
    join_with_previous: Option<&'static str>,
) -> RenderedLine {
    RenderedLine::from_styled_spans(
        4,
        vec![Span::styled(gutter, faint_style()), content],
        join_with_previous,
    )
}

fn user_lines(text: &str, wrap_width: usize) -> Vec<RenderedLine> {
    let prefix_style = accent_style().add_modifier(Modifier::BOLD);
    let text_style = Style::default()
        .fg(user_color())
        .add_modifier(Modifier::BOLD);
    let mut lines = Vec::new();
    for raw in text.lines() {
        let chunks = wrap_source_plain(raw, wrap_width.saturating_sub(2).max(8));
        for (chunk_idx, chunk) in chunks.into_iter().enumerate() {
            let prefix = if lines.is_empty() { "› " } else { "  " };
            let line = Line::from(vec![
                Span::styled(prefix, prefix_style),
                Span::styled(chunk.clone(), text_style),
            ]);
            lines.push(RenderedLine::plain(
                line,
                chunk,
                2,
                (chunk_idx > 0).then_some(""),
            ));
        }
    }
    lines.push(RenderedLine::empty());
    lines
}

fn thought_lines(text: &str, actor: Option<&str>, wrap_width: usize) -> Vec<RenderedLine> {
    let label = match actor {
        Some(actor) => t!(app::THINKING_ACTOR, actor = actor).into_owned(),
        None => t!(app::THINKING).into_owned(),
    };
    let label_style = faint_style().add_modifier(Modifier::ITALIC);
    let mut lines = vec![gutter_line("  ▾ ", Span::styled(label, label_style), None)];
    lines.extend(thought_body_lines(text, wrap_width));
    lines.push(RenderedLine::empty());
    lines
}

pub(super) fn thought_body_lines(text: &str, wrap_width: usize) -> Vec<RenderedLine> {
    let body_style = text_muted_style().add_modifier(Modifier::ITALIC);
    text.lines()
        .flat_map(|raw| {
            wrap_source_plain(raw, wrap_width.saturating_sub(4).max(8))
                .into_iter()
                .enumerate()
        })
        .map(|(chunk_idx, chunk)| {
            gutter_line(
                "  │ ",
                Span::styled(chunk, body_style),
                (chunk_idx > 0).then_some(""),
            )
        })
        .collect()
}

pub(super) fn assistant_actor_line(actor: &str) -> RenderedLine {
    RenderedLine::from_styled_spans(
        2,
        vec![
            Span::styled("  ", faint_style()),
            Span::styled(actor.to_owned(), faint_style()),
        ],
        None,
    )
}

fn assistant_lines(
    text: &str,
    actor: Option<&str>,
    wrap_width: usize,
) -> (Vec<RenderedLine>, Vec<String>) {
    let markdown = render_markdown_wrapped(text, wrap_width);
    let lines = actor
        .filter(|actor| !actor.is_empty())
        .map(assistant_actor_line)
        .into_iter()
        .chain(markdown.lines)
        .chain(std::iter::once(RenderedLine::empty()))
        .collect();
    (lines, markdown.code_blocks)
}

fn system_lines(text: &str, wrap_width: usize) -> Vec<RenderedLine> {
    let body_width = wrap_width.saturating_sub(4).max(8);
    let mut lines = Vec::new();
    for raw in sanitize_terminal_text(text).lines() {
        for wrapped in wrap_words(raw, body_width) {
            let prefix = if lines.is_empty() { "  · " } else { "    " };
            lines.push(RenderedLine::plain(
                Line::from(vec![
                    Span::styled(prefix, faint_style()),
                    Span::styled(wrapped.text.clone(), text_muted_style()),
                ]),
                wrapped.text,
                4,
                wrapped.join_with_previous,
            ));
        }
    }
    lines.push(RenderedLine::empty());
    lines
}

struct ToolCard<'a> {
    call_id: &'a str,
    status: &'a str,
    display: String,
    status_label: String,
    actor: Option<&'a str>,
    input: Option<&'a str>,
    output: &'a str,
    diffs: &'a [ToolDiff],
    focused: bool,
    expanded: bool,
    collapsible: bool,
}

fn tool_card_lines(card: &ToolCard<'_>, wrap_width: usize) -> Vec<RenderedLine> {
    let mut lines = tool_header_lines(card, wrap_width);
    let details = tool_detail_lines(card);
    let detail_width = wrap_width.saturating_sub(4).max(8);
    if card.expanded {
        for detail in &details {
            lines.extend(wrapped_detail_lines(detail, detail_width));
        }
        if details.len() > 5 && card.collapsible {
            let label = t!(app::TOOL_FEWER_LINES).into_owned();
            lines.push(tool_disclosure_line(card, "  ▾ ", label));
        }
        return lines;
    }
    let visible_indices = concise_detail_indices(&details, card.status);
    for detail in visible_indices
        .iter()
        .filter_map(|index| details.get(*index))
    {
        lines.extend(wrapped_detail_lines(detail, detail_width));
    }
    let hidden_input = card.input.map_or(0, |input| input.lines().count());
    let hidden = details
        .len()
        .saturating_sub(visible_indices.len())
        .saturating_add(hidden_input);
    if hidden > 0 {
        let label = t!(app::TOOL_MORE_LINES, count = hidden).into_owned();
        lines.push(tool_disclosure_line(card, "  ▸ ", label));
    }
    lines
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
    wrap_source_plain(&detail.text, width)
        .into_iter()
        .enumerate()
        .map(move |(chunk_index, chunk)| {
            gutter_line(
                "  │ ",
                Span::styled(chunk, style),
                (chunk_index > 0).then_some(""),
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

fn tool_display_text(
    title: &str,
    command: Option<&str>,
    target: Option<&str>,
    locations: &[String],
) -> String {
    if let Some(command) = command.filter(|command| !command.trim().is_empty()) {
        return format!("$ {}", sanitize_terminal_text(command));
    }
    let clean_title = sanitize_single_line(title);
    if let Some(target) = target.filter(|target| !target.trim().is_empty()) {
        return format!("{clean_title} {}", sanitize_terminal_text(target));
    }
    if let Some(location) = locations
        .first()
        .filter(|location| !location.trim().is_empty())
    {
        return format!("{clean_title} {location}");
    }
    clean_title
}

fn tool_header_lines(card: &ToolCard<'_>, wrap_width: usize) -> Vec<RenderedLine> {
    let (glyph, color) = match card.status {
        "completed" | "done" | "ok" => ("✓", ok_color()),
        "failed" | "error" => ("×", err_color()),
        "cancelled" => ("⊘", warn_color()),
        "waiting" | "pending" | "queued" | "paused" => ("◌", text_muted_color()),
        _ => ("●", tool_color()),
    };
    let suffix = match card.actor {
        Some(actor) => format!("  {} · {actor}", card.status_label),
        None => format!("  {}", card.status_label),
    };
    let display_style = if card.focused {
        accent_style().add_modifier(Modifier::BOLD)
    } else {
        text_muted_style()
    };
    let body_width = wrap_width.saturating_sub(4).max(8);
    let first_width = body_width.saturating_sub(suffix.width()).max(8);
    let raw_lines: Vec<&str> = if card.display.is_empty() {
        vec![""]
    } else {
        card.display.lines().collect()
    };
    let mut lines = Vec::new();
    for (raw_index, raw) in raw_lines.into_iter().enumerate() {
        let width = if raw_index == 0 {
            first_width
        } else {
            body_width
        };
        for (chunk_index, chunk) in wrap_source_plain(raw, width).into_iter().enumerate() {
            let chunk_span = Span::styled(chunk, display_style);
            let line = if raw_index == 0 && chunk_index == 0 {
                RenderedLine::from_styled_spans(
                    4,
                    vec![
                        Span::styled(format!("  {glyph} "), Style::default().fg(color)),
                        chunk_span,
                        Span::styled(suffix.clone(), faint_style()),
                    ],
                    None,
                )
            } else {
                gutter_line("    ", chunk_span, (chunk_index > 0).then_some(""))
            };
            lines.push(line.with_tool_card_key(card.call_id));
        }
    }
    lines
}

fn tool_detail_lines(card: &ToolCard<'_>) -> Vec<ToolLine> {
    let mut lines = Vec::new();
    if card.expanded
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
