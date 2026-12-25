use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::markdown::wrap_words;
use crate::tui_app::render_transcript::complete_tool_lines;
use crate::tui_app::selection::expand_line_tabs;
use crate::tui_app::state::{TranscriptItem, TuiState};
use crate::tui_app::theme::{
    accent_style, err_color, ok_color, text_faint_color, text_muted_color, text_muted_style,
    text_strong_style, tool_color, warn_color,
};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, ScrollZone, render_screen_chrome, render_scrollbar,
};
use crate::tui_app::worker_display::{tier_label, worker_configuration, worker_status_color};
use crate::tui_app::worker_transcript_rows::scoped_stream_key;
use crate::tui_app::worker_tree::{
    WorkerActivity, WorkerKey, WorkerNode, WorkerTextKind, first_nonempty_line, worker_error_detail,
};

pub(crate) fn render_worker_inspector(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    worker_key: &WorkerKey,
    scroll: usize,
    hit_map: &mut HitMap,
) {
    let hints = [
        ("↑↓/Wheel", t!(app::HINT_SCROLL), None),
        ("Esc", t!(app::HINT_BACK), Some(HitTarget::CloseOverlay)),
    ];
    let title = state.streaming.workers.get(worker_key).map_or_else(
        || t!(app::WORKER_UNAVAILABLE_TITLE).into_owned(),
        |node| format!("{} · {} ", tier_label(&node.tier), node.name),
    );
    let right_spans = vec![Span::styled(title, accent_style())];
    let body = render_screen_chrome(
        frame,
        area,
        &[
            "acpc",
            t!(app::BREADCRUMB_WORKERS).as_ref(),
            t!(app::BREADCRUMB_INSPECTOR).as_ref(),
        ],
        right_spans,
        &hints,
        hit_map,
    );
    hit_map.push_scroll_zone(body, ScrollZone::OverlayList);
    let width = body.width.max(24) as usize;
    let lines = state.streaming.workers.get(worker_key).map_or_else(
        || {
            vec![Line::from(Span::styled(
                t!(app::WORKER_GONE),
                text_muted_style(),
            ))]
        },
        |node| inspector_lines(state, node, width),
    );
    let total = lines.len();
    let view_h = body.height as usize;
    let max_scroll = total.saturating_sub(view_h);
    let clamped = scroll.min(max_scroll);
    let visible: Vec<Line<'static>> = lines
        .into_iter()
        .skip(clamped)
        .take(view_h)
        .map(expand_line_tabs)
        .collect();
    frame.render_widget(
        Paragraph::new(visible),
        Rect::new(body.x, body.y, body.width.saturating_sub(1), body.height),
    );
    if let Some(sb) = render_scrollbar(
        frame,
        body,
        total,
        view_h,
        clamped,
        state.viewport.active_scrollbar_drag == Some(ScrollZone::OverlayList),
    ) {
        hit_map.push_scrollbar(ScrollZone::OverlayList, sb);
    }
}

pub(crate) fn worker_inspector_line_count(
    state: &TuiState,
    worker_key: &WorkerKey,
    width: usize,
) -> usize {
    state
        .streaming
        .workers
        .get(worker_key)
        .map_or(1, |node| inspector_lines(state, node, width).len())
}

fn inspector_lines(state: &TuiState, node: &WorkerNode, screen_width: usize) -> Vec<Line<'static>> {
    let width = screen_width.saturating_sub(1);
    let mut lines = inspector_header_lines(state, node, width);
    lines.extend(inspector_status_lines(node, width));
    let error = banner_error(node);
    if !error.is_empty() {
        push_notice(&mut lines, &error, width, "×", err_color());
    }
    if !node.warning.is_empty() {
        push_notice(&mut lines, &node.warning, width, "!", warn_color());
    }
    push_section(&mut lines, t!(app::SECTION_TASK).as_ref());
    push_text_or_placeholder(&mut lines, &node.task, t!(app::NO_TASK).as_ref(), width);
    push_section(&mut lines, t!(app::SECTION_TIMELINE).as_ref());
    push_timeline(&mut lines, node, width);
    push_section(&mut lines, t!(app::SECTION_LIVE_ACTIVITY).as_ref());
    push_live_activity(&mut lines, state, node, width);
    push_section(&mut lines, t!(app::SECTION_REPORT).as_ref());
    push_text_or_placeholder(&mut lines, &node.report, t!(app::NO_REPORT).as_ref(), width);
    lines
}

fn banner_error(node: &WorkerNode) -> String {
    let error = worker_error_detail(node);
    if node.report.contains(&error) {
        first_nonempty_line(&error)
    } else {
        error
    }
}

fn inspector_header_lines(state: &TuiState, node: &WorkerNode, width: usize) -> Vec<Line<'static>> {
    let usage = if node.usage.label().is_empty() {
        t!(app::NO_USAGE).into_owned()
    } else {
        node.usage.label()
    };
    let header = format!(
        "{} {} · {} · {} · {}",
        tier_label(&node.tier),
        node.name,
        worker_configuration(node, state),
        node.status.label(),
        usage
    );
    let header = header.split_whitespace().collect::<Vec<_>>().join(" ");
    wrap_words(&header, width.saturating_sub(2).max(12))
        .into_iter()
        .map(|row| {
            Line::from(Span::styled(
                row.text,
                text_strong_style().add_modifier(Modifier::BOLD),
            ))
        })
        .collect()
}

fn inspector_status_lines(node: &WorkerNode, width: usize) -> Vec<Line<'static>> {
    let mut meta = vec![t!(app::META_STATUS, value = node.status.label()).into_owned()];
    if let Some(reason) = &node.stop_reason {
        meta.push(t!(app::META_STOP, reason = reason).into_owned());
    }
    meta.extend(node.awaited_slot.clone());
    let elapsed = node.elapsed_label();
    if !elapsed.is_empty() {
        meta.push(t!(app::META_ELAPSED, elapsed = elapsed).into_owned());
    }
    if !node.cwd.is_empty() {
        meta.push(t!(app::META_CWD, cwd = node.cwd).into_owned());
    }
    let status_style = Style::default().fg(worker_status_color(node.status));
    wrap_words(&meta.join(" · "), width.saturating_sub(4).max(12))
        .into_iter()
        .enumerate()
        .map(|(index, row)| {
            let prefix = if index == 0 { "  ● " } else { "    " };
            Line::from(vec![
                Span::styled(prefix, status_style),
                Span::styled(row.text, text_muted_style()),
            ])
        })
        .collect()
}

fn push_timeline(lines: &mut Vec<Line<'static>>, node: &WorkerNode, width: usize) {
    if node.messages.is_empty() {
        lines.push(muted_line(t!(app::NO_MESSAGES).as_ref()));
    }
    for message in &node.messages {
        let (arrow, label, color) = if message.dispatched {
            ("→", t!(app::DISPATCHED), tool_color())
        } else {
            ("←", t!(app::REPORTED), ok_color())
        };
        lines.push(Line::from(vec![
            Span::styled(
                format!("  {arrow} "),
                Style::default().fg(color).add_modifier(Modifier::BOLD),
            ),
            Span::styled(label, accent_style().add_modifier(Modifier::BOLD)),
        ]));
        push_wrapped(lines, &message.text, width, "    ");
    }
}

fn push_live_activity(
    lines: &mut Vec<Line<'static>>,
    state: &TuiState,
    node: &WorkerNode,
    width: usize,
) {
    if node.activity.is_empty() {
        lines.push(muted_line(t!(app::NO_ACTIVITY).as_ref()));
    }
    for item in &node.activity {
        match item {
            WorkerActivity::Tool {
                call_id,
                title,
                status,
            } => match worker_tool_row(state, &node.session_id, call_id) {
                Some(row) => lines.extend(
                    complete_tool_lines(row, width)
                        .into_iter()
                        .map(|rendered| rendered.line),
                ),
                None => lines.push(tool_activity_line(title, status)),
            },
            WorkerActivity::Text { kind, text, .. } => {
                let label = match kind {
                    WorkerTextKind::Thought => t!(app::ACTIVITY_THINKING),
                    WorkerTextKind::Output => t!(app::ACTIVITY_OUTPUT),
                    WorkerTextKind::Plan => t!(app::ACTIVITY_PLAN),
                };
                lines.push(Line::from(Span::styled(
                    format!("  {label}"),
                    accent_style(),
                )));
                push_wrapped(lines, text, width, "    ");
            }
        }
    }
}

fn worker_tool_row<'a>(
    state: &'a TuiState,
    session_id: &str,
    call_id: &str,
) -> Option<&'a TranscriptItem> {
    let scoped_id = scoped_stream_key(session_id, call_id);
    state
        .streaming
        .transcript
        .iter()
        .rev()
        .find(|item| matches!(item, TranscriptItem::Tool { call_id, .. } if *call_id == scoped_id))
}

fn tool_activity_line(title: &str, status: &str) -> Line<'static> {
    let (glyph, color) = match status {
        "completed" | "done" | "ok" => ("✓", ok_color()),
        "failed" | "error" => ("×", err_color()),
        "cancelled" => ("⊘", warn_color()),
        "waiting" | "pending" | "queued" => ("◌", text_muted_color()),
        _ => ("●", tool_color()),
    };
    Line::from(vec![
        Span::styled(format!("  {glyph} "), Style::default().fg(color)),
        Span::styled(title.to_owned(), text_muted_style()),
        Span::styled(
            format!("  {status}"),
            Style::default().fg(text_faint_color()),
        ),
    ])
}

fn push_text_or_placeholder(
    lines: &mut Vec<Line<'static>>,
    text: &str,
    placeholder: &str,
    width: usize,
) {
    if text.is_empty() {
        lines.push(muted_line(placeholder));
    } else {
        push_wrapped(lines, text, width, "  ");
    }
}

fn push_notice(
    lines: &mut Vec<Line<'static>>,
    text: &str,
    width: usize,
    glyph: &str,
    color: ratatui::style::Color,
) {
    let body_width = width.saturating_sub(4).max(12);
    let clean = crate::tui_app::text_sanitize::sanitize_terminal_text(text);
    for raw in clean.lines() {
        for (index, row) in wrap_words(raw, body_width).into_iter().enumerate() {
            let prefix = if index == 0 {
                format!("  {glyph} ")
            } else {
                "    ".to_owned()
            };
            lines.push(Line::from(vec![
                Span::styled(prefix, Style::default().fg(color)),
                Span::styled(row.text, Style::default().fg(color)),
            ]));
        }
    }
}

fn push_section(lines: &mut Vec<Line<'static>>, title: &str) {
    lines.push(Line::raw(""));
    lines.push(Line::from(Span::styled(
        title.to_owned(),
        accent_style().add_modifier(Modifier::BOLD),
    )));
}

fn push_wrapped(lines: &mut Vec<Line<'static>>, text: &str, width: usize, prefix: &str) {
    let body_width = width.saturating_sub(prefix.len()).max(12);
    for raw in text.lines() {
        for row in wrap_words(raw, body_width) {
            lines.push(Line::from(vec![
                Span::styled(prefix.to_owned(), Style::default().fg(text_faint_color())),
                Span::styled(row.text, text_muted_style()),
            ]));
        }
    }
}

fn muted_line(text: &str) -> Line<'static> {
    Line::from(Span::styled(text.to_owned(), text_muted_style()))
}
