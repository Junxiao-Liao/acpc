use std::borrow::Cow;

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use rust_i18n::t;

use super::tool_card::{ToolDisplay, tool_lines};
use crate::strings::app;
use crate::tui_app::markdown::{WrappedRow, render_markdown_wrapped, wrap_words};
use crate::tui_app::selection::RenderedLine;
use crate::tui_app::state::{FocusedTranscriptItem, PlanStep, TranscriptItem, TuiState};
use crate::tui_app::text_sanitize::sanitize_terminal_text;
use crate::tui_app::theme::{
    accent_style, err_color, ok_color, text_faint_color, text_muted_color, text_muted_style,
    tool_color, user_color,
};

const COMPLETED_STEP: &str = "completed";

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
            let display = ToolDisplay {
                actor: orchestrated_actor(state, actor.as_deref()),
                focused: matches!(
                    &state.streaming.focused_transcript_item,
                    Some(FocusedTranscriptItem::ToolCard(id)) if id == call_id
                ),
                expanded: full_detail || state.streaming.expanded_tool_cards.contains(call_id),
                collapsible: !full_detail,
            };
            (tool_lines(item, display, wrap_width), Vec::new())
        }
        TranscriptItem::WorkerAnchor(_) | TranscriptItem::Research(_) => (Vec::new(), Vec::new()),
        TranscriptItem::Plan(steps) => (plan_lines(steps, wrap_width), Vec::new()),
        TranscriptItem::System(text) => {
            let lines = marked_lines("·", faint_style(), text, text_muted_style(), wrap_width);
            (lines, Vec::new())
        }
        TranscriptItem::Error(text) => {
            let style = Style::default().fg(err_color());
            (
                marked_lines("×", style, text, style, wrap_width),
                Vec::new(),
            )
        }
    }
}

pub(crate) fn end_compact_rows(lines: &mut Vec<RenderedLine>) {
    if lines.last().is_some_and(|last| last.line.width() > 0) {
        lines.push(RenderedLine::empty());
    }
}

fn orchestrated_actor<'a>(state: &TuiState, actor: Option<&'a str>) -> Option<&'a str> {
    actor.filter(|actor| state.delegates_work() && !actor.is_empty())
}

pub(super) fn faint_style() -> Style {
    Style::default().fg(text_faint_color())
}

pub(super) fn gutter_line(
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
    let text_style = Style::default()
        .fg(user_color())
        .add_modifier(Modifier::BOLD);
    let mark_style = accent_style().add_modifier(Modifier::BOLD);
    prompt_lines("› ", mark_style, text, text_style, wrap_width)
}

pub(super) fn waiting_prompt_lines(text: &str, wrap_width: usize) -> Vec<RenderedLine> {
    let style = text_muted_style();
    prompt_lines("◌ ", style, text, style, wrap_width)
}

fn prompt_lines(
    mark: &'static str,
    mark_style: Style,
    text: &str,
    text_style: Style,
    wrap_width: usize,
) -> Vec<RenderedLine> {
    text.lines()
        .flat_map(|line| wrap_words(line, wrap_width.saturating_sub(2).max(8)))
        .enumerate()
        .map(|(index, row)| {
            let mark = if index == 0 { mark } else { "  " };
            let line = Line::from(vec![
                Span::styled(mark, mark_style),
                Span::styled(row.text.clone(), text_style),
            ]);
            RenderedLine::plain(line, row.text, 2, row.join_with_previous)
        })
        .chain(std::iter::once(RenderedLine::empty()))
        .collect()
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
        .flat_map(|raw| wrap_words(raw, wrap_width.saturating_sub(4).max(8)))
        .map(|row| {
            let text = Span::styled(row.text, body_style);
            gutter_line("  │ ", text, row.join_with_previous)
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

fn hanging_rows(line: &str, width: usize) -> Vec<(usize, WrappedRow)> {
    let words = line.trim_start_matches(' ');
    let indent = (line.len() - words.len()).min(width / 2);
    wrap_words(words, width - indent)
        .into_iter()
        .map(|row| match row.join_with_previous {
            Some(_) => (indent, row),
            None => {
                let text = format!("{}{}", " ".repeat(indent), row.text);
                (0, WrappedRow { text, ..row })
            }
        })
        .collect()
}

fn marked_lines(
    mark: &str,
    mark_style: Style,
    text: &str,
    text_style: Style,
    wrap_width: usize,
) -> Vec<RenderedLine> {
    let body_width = wrap_width.saturating_sub(4).max(8);
    sanitize_terminal_text(text)
        .lines()
        .flat_map(|line| hanging_rows(line, body_width))
        .enumerate()
        .map(|(index, (indent, row))| {
            let mark = if index == 0 { mark } else { " " };
            RenderedLine::plain(
                Line::from(vec![
                    Span::styled(format!("  {mark} {}", " ".repeat(indent)), mark_style),
                    Span::styled(row.text.clone(), text_style),
                ]),
                row.text,
                4 + indent,
                row.join_with_previous,
            )
        })
        .chain(std::iter::once(RenderedLine::empty()))
        .collect()
}

fn plan_title(steps: &[PlanStep]) -> String {
    let completed = steps
        .iter()
        .filter(|step| step.status == COMPLETED_STEP)
        .count();
    if steps.iter().all(|step| step.status.is_empty()) {
        t!(app::PLAN).into_owned()
    } else {
        t!(
            app::PLAN_PROGRESS,
            completed = completed,
            count = steps.len()
        )
        .into_owned()
    }
}

fn plan_lines(steps: &[PlanStep], wrap_width: usize) -> Vec<RenderedLine> {
    let title = Span::styled(plan_title(steps), text_muted_style());
    let body = steps.iter().flat_map(|step| {
        let (mark, color) = step_mark(&step.status);
        let style = Style::default().fg(color);
        wrap_words(&step.text, wrap_width.saturating_sub(4).max(8))
            .into_iter()
            .enumerate()
            .map(move |(index, row)| {
                let mark = if index == 0 { mark } else { " " };
                let line = vec![
                    Span::styled(format!("  {mark} "), style),
                    Span::styled(row.text, text_muted_style()),
                ];
                RenderedLine::from_styled_spans(4, line, row.join_with_previous)
            })
    });
    std::iter::once(gutter_line("  ", title, None))
        .chain(body)
        .chain(std::iter::once(RenderedLine::empty()))
        .collect()
}

pub(crate) fn plan_text(steps: &[PlanStep]) -> String {
    steps
        .iter()
        .map(|step| match step_mark(&step.status).0 {
            " " => step.text.clone(),
            mark => format!("{mark} {}", step.text),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn step_mark(status: &str) -> (&'static str, Color) {
    match status {
        "" => (" ", text_muted_color()),
        COMPLETED_STEP => ("✓", ok_color()),
        "in_progress" => ("●", tool_color()),
        _ => ("◌", text_muted_color()),
    }
}
