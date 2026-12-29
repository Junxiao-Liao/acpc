use ratatui::style::{Modifier, Style};
use ratatui::text::Span;
use unicode_width::UnicodeWidthStr;

use crate::tui_app::markdown::{RenderedMarkdown, render_markdown_wrapped};
use crate::tui_app::render::truncate_width;
use crate::tui_app::render_transcript::faint_style;
use crate::tui_app::selection::RenderedLine;
use crate::tui_app::state::{TuiState, WorkerReport};
use crate::tui_app::theme::{text_color, text_muted_color, text_muted_style};
use crate::tui_app::transcript_folds::line_count_label;
use crate::tui_app::worker_display::worker_status_color;
use crate::tui_app::worker_tree::{first_nonempty_line, report_without_worker_name};
use crate::worker_status::WorkerStatus;

const BODY_GUTTER: &str = "  │";
const NARROWEST_FIRST_LINE: usize = 8;

pub(crate) fn worker_message_lines(
    state: &TuiState,
    report: &WorkerReport,
    row: usize,
    wrap_width: usize,
) -> RenderedMarkdown {
    let full_detail = state.streaming.full_detail;
    let is_open = full_detail || state.streaming.expanded_transcript_folds.contains(&row);
    let sender = state
        .worker_key_for_session(&report.worker)
        .and_then(|key| state.streaming.workers.get(&key));
    let text = sender.map_or(report.text.as_str(), |node| node.whole_report(&report.text));
    let heading = heading_line(report, text, is_open, wrap_width);
    let heading = if full_detail {
        heading
    } else {
        heading.with_fold_key(row)
    };
    if !is_open {
        return RenderedMarkdown {
            lines: vec![heading],
            code_blocks: Vec::new(),
        };
    }
    let body = render_markdown_wrapped(text, wrap_width.saturating_sub(BODY_GUTTER.width()));
    let gutter = Span::styled(BODY_GUTTER, faint_style());
    RenderedMarkdown {
        lines: std::iter::once(heading)
            .chain(
                body.lines
                    .into_iter()
                    .map(|line| line.with_gutter(gutter.clone())),
            )
            .chain([RenderedLine::empty()])
            .collect(),
        code_blocks: body.code_blocks,
    }
}

fn first_line(report: &WorkerReport, text: &str) -> String {
    first_nonempty_line(&report_without_worker_name(text, &report.name))
}

fn heading_line(
    report: &WorkerReport,
    text: &str,
    is_open: bool,
    wrap_width: usize,
) -> RenderedLine {
    let disclosure = if is_open { "  ▾ " } else { "  ▸ " };
    let name = Span::styled(
        report.name.clone(),
        Style::default()
            .fg(text_color())
            .add_modifier(Modifier::BOLD),
    );
    let bad_end = report
        .end
        .filter(|end| matches!(end, WorkerStatus::Failed | WorkerStatus::Cancelled));
    let separator = match bad_end {
        Some(end) => Span::styled(
            format!(" {} ", end.glyph()),
            Style::default().fg(worker_status_color(end)),
        ),
        None if is_open => Span::raw(""),
        None => Span::styled(": ", text_muted_style()),
    };
    let count = Some(text.trim().lines().count())
        .filter(|count| *count > 1 && !is_open)
        .map(|count| format!(" ({})", line_count_label(count)));
    let mut spans = vec![
        Span::styled(disclosure, Style::default().fg(text_muted_color())),
        name,
    ];
    spans.push(separator);
    let used: usize = spans.iter().map(|span| span.content.width()).sum::<usize>()
        + count.as_deref().map_or(0, UnicodeWidthStr::width);
    if !is_open {
        let room = wrap_width.saturating_sub(used).max(NARROWEST_FIRST_LINE);
        let first = truncate_width(&first_line(report, text), room);
        spans.push(Span::styled(first, text_muted_style()));
    }
    spans.extend(count.map(|count| Span::styled(count, faint_style())));
    RenderedLine::from_styled_spans(disclosure.width(), spans, None)
}
