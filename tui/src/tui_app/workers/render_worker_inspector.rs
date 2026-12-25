use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::markdown::{wrap_name, wrap_words};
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
use crate::tui_app::worker_display::{
    join_nonempty, tier_label, worker_configuration, worker_mark, worker_needs_approval,
};
use crate::tui_app::worker_transcript_rows::scoped_stream_key;
use crate::tui_app::worker_tree::{
    WorkerActivity, WorkerKey, WorkerMessage, WorkerNode, WorkerStatus, WorkerTextKind,
    first_nonempty_line, worker_error_detail,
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
    let body = render_screen_chrome(
        frame,
        area,
        &["acpc", t!(app::BREADCRUMB_WORKERS).as_ref()],
        Vec::new(),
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
    let error = banner_error(node);
    if !error.is_empty() {
        push_notice(&mut lines, &error, width, "×", err_color());
    }
    if !node.warning.is_empty() {
        push_notice(&mut lines, &node.warning, width, "!", warn_color());
    }
    for message in &node.messages {
        push_message(&mut lines, message, width);
    }
    push_live_activity(&mut lines, state, node, width);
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
    let (glyph, color) = worker_mark(state, node);
    let in_state = Style::default().fg(color);
    let title = format!("{} · {}", tier_label(&node.tier), node.name);
    let composition = [worker_configuration(node, state), node.usage.label()];
    let rows = [
        ("", title, text_strong_style().add_modifier(Modifier::BOLD)),
        (
            glyph,
            state_label(state, node),
            in_state.add_modifier(Modifier::BOLD),
        ),
        ("", join_nonempty(composition.to_vec()), text_muted_style()),
        ("", node.cwd.clone(), text_muted_style()),
    ];
    rows.into_iter()
        .filter(|(_, text, _)| !text.is_empty())
        .flat_map(|(glyph, text, style)| {
            let indent = if glyph.is_empty() {
                String::new()
            } else {
                format!("{glyph} ")
            };
            wrap_name(&text, width.saturating_sub(4))
                .into_iter()
                .enumerate()
                .map(move |(index, row)| {
                    let start = if index == 0 { indent.as_str() } else { "" };
                    Line::from(Span::styled(format!("  {start}{row}"), style))
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

fn state_label(state: &TuiState, node: &WorkerNode) -> String {
    let status = node.status.label().into_owned();
    let unusual_stop = node
        .stop_reason
        .clone()
        .filter(|reason| node.status == WorkerStatus::Failed && reason != "error");
    let approval =
        worker_needs_approval(state, node).then(|| t!(app::APPROVAL_REQUIRED).into_owned());
    join_nonempty(
        [
            Some(status),
            approval,
            unusual_stop,
            node.awaited_slot.clone(),
            Some(node.elapsed_label()),
        ]
        .into_iter()
        .flatten()
        .collect(),
    )
}

fn push_message(lines: &mut Vec<Line<'static>>, message: &WorkerMessage, width: usize) {
    let title = if message.dispatched {
        t!(app::SECTION_TASK)
    } else {
        t!(app::SECTION_REPORT)
    };
    push_section(lines, title.as_ref());
    push_wrapped(lines, &message.text, width, "  ");
}

fn push_live_activity(
    lines: &mut Vec<Line<'static>>,
    state: &TuiState,
    node: &WorkerNode,
    width: usize,
) {
    let activity: Vec<&WorkerActivity> = node
        .activity
        .iter()
        .filter(|item| !is_shown_as_report(node, item))
        .collect();
    if !activity.is_empty() {
        push_section(lines, t!(app::SECTION_LIVE_ACTIVITY).as_ref());
    }
    for item in activity {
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

fn is_shown_as_report(node: &WorkerNode, item: &WorkerActivity) -> bool {
    matches!(
        item,
        WorkerActivity::Text { kind: WorkerTextKind::Output, text, .. }
            if text.trim() == node.report.trim()
    )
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
