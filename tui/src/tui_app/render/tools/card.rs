use ratatui::style::Style;
use ratatui::text::Span;
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use super::arguments::arguments_beyond;
use super::detail_lines::{DetailLine, change_lines, image_rows, output_lines, preview, wrapped};
use super::fields::{tool_status_is_active, tool_status_is_failure};
use super::heading::ToolHeading;
use crate::strings::app;
use crate::tui_app::markdown::{WrappedRow, wrap_words};
use crate::tui_app::render::transcript_blocks::{faint_style, gutter_line};
use crate::tui_app::selection::RenderedLine;
use crate::tui_app::state::{ToolCall, TuiState};
use crate::tui_app::theme::{
    err_color, ok_color, text_muted_color, text_muted_style, tool_color, warn_color,
};
use crate::tui_app::transcript_folds::line_count_label;

const GUTTER: usize = 4;
const SUFFIX_GAP: usize = 2;
const SEPARATOR: &str = " · ";
const LINES_WITHOUT_COLLAPSE_ROW: usize = 5;

#[derive(Clone, Copy)]
pub(crate) struct ToolDisplay {
    pub expanded: bool,
    pub collapsible: bool,
}

impl ToolDisplay {
    pub(crate) fn of(state: &TuiState, call: &ToolCall) -> Self {
        let full_detail = state.streaming.full_detail;
        Self {
            expanded: full_detail || state.streaming.expanded_tool_cards.contains(&call.call_id),
            collapsible: !full_detail,
        }
    }
}

pub(crate) fn tool_lines(
    call: &ToolCall,
    display: ToolDisplay,
    wrap_width: usize,
) -> Vec<RenderedLine> {
    let heading = ToolHeading::of(call);
    let output = output_lines(&call.output);
    let body_width = wrap_width.saturating_sub(GUTTER).max(8);
    if display.expanded {
        let whole = heading.whole();
        let arguments = arguments_beyond(&whole, call).into_iter();
        let details: Vec<DetailLine> = arguments
            .map(DetailLine::Argument)
            .chain(output.into_iter().map(DetailLine::Output))
            .chain(change_lines(&call.diffs, &whole))
            .collect();
        let end = (details.len() > LINES_WITHOUT_COLLAPSE_ROW && display.collapsible)
            .then(|| disclosure_line(call, "  ▾ ", t!(app::TOOL_FEWER_LINES).into_owned()));
        let mut rows: Vec<WrappedRow> = whole
            .lines()
            .chain(whole.is_empty().then_some(""))
            .flat_map(|line| wrap_words(line, body_width))
            .collect();
        let suffix = suffix_of(call, None);
        let last_width = rows.last().map_or(0, |row| row.text.width());
        if last_width + width_of(&suffix) > body_width {
            rows.push(WrappedRow::default());
        }
        return header_lines(call, rows, &suffix)
            .into_iter()
            .chain(image_rows(&call.images, body_width))
            .chain(details.iter().flat_map(|line| wrapped(line, body_width)))
            .chain(end)
            .collect();
    }
    let shown = preview(call, &output);
    let shows_all = shown.lines.len() == output.len();
    let suffix = suffix_of(
        call,
        (!shows_all && shown.hidden_after.is_none()).then_some(output.len()),
    );
    let heading_width = body_width.saturating_sub(width_of(&suffix)).max(8);
    let row = WrappedRow {
        text: heading.in_one_row(heading_width),
        join_with_previous: None,
    };
    header_lines(call, vec![row], &suffix)
        .into_iter()
        .chain(image_rows(&call.images, body_width))
        .chain(shown.lines.iter().flat_map(|line| line.rows(body_width)))
        .chain(shown.hidden_after.map(|count| {
            let label = if count == 1 {
                t!(app::TOOL_ONE_MORE_LINE)
            } else {
                t!(app::TOOL_MORE_LINES, count = count)
            };
            disclosure_line(call, "  ▸ ", label.into_owned())
        }))
        .collect()
}

pub(crate) fn tool_heading(call: &ToolCall) -> String {
    ToolHeading::of(call).whole()
}

pub(crate) fn tool_title_row(call: &ToolCall, width: usize) -> String {
    ToolHeading::of(call).in_one_row(width)
}

pub(crate) fn failed(call: &ToolCall) -> bool {
    !tool_status_is_active(&call.status)
        && (tool_status_is_failure(&call.status) || call.exit_code.is_some_and(|code| code != 0))
}

fn disclosure_line(call: &ToolCall, gutter: &'static str, label: String) -> RenderedLine {
    gutter_line(gutter, Span::styled(label, faint_style()), None).with_tool_card_key(&call.call_id)
}

fn suffix_of(call: &ToolCall, output_lines: Option<usize>) -> Vec<Span<'static>> {
    let colored = |text: String, color| Span::styled(text, Style::default().fg(color));
    let faint = |text: String| Span::styled(text, faint_style());
    let state = match call.exit_code.filter(|_| failed(call)) {
        Some(code) if code != 0 => Some(colored(
            t!(app::EXIT_CODE, code = code).into_owned(),
            err_color(),
        )),
        _ if failed(call) => Some(colored(
            t!(app::WORKER_STATUS_FAILED).into_owned(),
            err_color(),
        )),
        _ => match call.status.as_str() {
            "completed" | "done" | "ok" => None,
            "in_progress" => Some(faint(t!(app::WORKER_STATUS_RUNNING).into_owned())),
            "pending" => Some(faint(t!(app::WORKER_STATUS_WAITING).into_owned())),
            other => Some(faint(other.to_owned())),
        },
    };
    let changed = |count: usize, sign: &str, color| {
        (count > 0).then(|| colored(format!("{sign}{count}"), color))
    };
    let added = changed(
        call.diffs.iter().map(|diff| diff.added).sum(),
        "+",
        ok_color(),
    );
    let removed = changed(
        call.diffs.iter().map(|diff| diff.removed).sum(),
        "−",
        err_color(),
    );
    let counts = match (added, removed) {
        (Some(added), Some(removed)) => vec![added, Span::raw(" "), removed],
        (added, removed) => added.into_iter().chain(removed).collect(),
    };
    let lines = output_lines
        .filter(|count| *count > 0 && call.diffs.is_empty())
        .map(|count| faint(line_count_label(count)));
    let parts = [
        state.into_iter().collect(),
        counts,
        lines.into_iter().collect::<Vec<_>>(),
    ];
    parts
        .into_iter()
        .filter(|part| !part.is_empty())
        .enumerate()
        .flat_map(|(index, part)| {
            let before = if index == 0 {
                Span::raw(" ".repeat(SUFFIX_GAP))
            } else {
                faint(SEPARATOR.to_owned())
            };
            std::iter::once(before).chain(part)
        })
        .collect()
}

fn width_of(spans: &[Span<'_>]) -> usize {
    spans.iter().map(Span::width).sum()
}

fn header_lines(
    call: &ToolCall,
    rows: Vec<WrappedRow>,
    suffix: &[Span<'static>],
) -> Vec<RenderedLine> {
    let (glyph, color) = match call.status.as_str() {
        _ if failed(call) => ("×", err_color()),
        "completed" | "done" | "ok" => ("✓", ok_color()),
        "cancelled" => ("⊘", warn_color()),
        "waiting" | "pending" | "queued" | "paused" => ("◌", text_muted_color()),
        _ => ("●", tool_color()),
    };
    let last = rows.len().saturating_sub(1);
    rows.into_iter()
        .enumerate()
        .map(|(index, row)| {
            let mark = if index == 0 {
                Span::styled(format!("  {glyph} "), Style::default().fg(color))
            } else {
                Span::raw(" ".repeat(GUTTER))
            };
            let heading = Span::styled(row.text, text_muted_style());
            let suffix = suffix.iter().filter(|_| index == last).cloned();
            let spans = [mark, heading].into_iter().chain(suffix).collect();
            RenderedLine::from_styled_spans(GUTTER, spans, row.join_with_previous)
                .with_tool_card_key(&call.call_id)
        })
        .collect()
}
