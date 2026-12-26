use std::collections::HashMap;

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
use crate::tui_app::state::{RenderMetrics, TranscriptItem, TuiState};
use crate::tui_app::theme::{
    ThemeId, accent_style, active_theme, err_color, ok_color, text_faint_color, text_muted_color,
    text_muted_style, tool_color, warn_color,
};
use crate::tui_app::ui_chrome::{HitTarget, ScrollZone, render_screen_chrome, render_scrollbar};
use crate::tui_app::worker_display::{
    join_nonempty, tier_label, worker_configuration, worker_mark, worker_needs_approval,
};
use crate::tui_app::worker_transcript_rows::scoped_stream_key;
use crate::tui_app::worker_tree::{
    WorkerActivity, WorkerKey, WorkerMessage, WorkerNode, WorkerTextKind, worker_error_detail,
};

#[derive(PartialEq, Eq)]
struct InspectedVersion {
    worker: WorkerKey,
    transcript_version: u64,
    width: usize,
    theme: ThemeId,
}

pub(crate) struct InspectedWorker {
    version: InspectedVersion,
    lines: Vec<Line<'static>>,
}

pub(crate) fn render_worker_inspector(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    worker_key: &WorkerKey,
    scroll: usize,
    metrics: &mut RenderMetrics,
) {
    let hit_map = &mut metrics.hit_map;
    let hints = [
        ("↑↓", t!(app::HINT_SCROLL), None),
        ("Esc", t!(app::HINT_BACK), Some(HitTarget::CloseOverlay)),
    ];
    let node = state.streaming.workers.get(worker_key);
    let name = node.map_or_else(
        || t!(app::WORKERS_TITLE).into_owned(),
        |node| format!("{} · {}", tier_label(&node.tier), node.name),
    );
    let body = render_screen_chrome(frame, area, &["acpc", &name], Vec::new(), &hints, hit_map);
    hit_map.push_scroll_zone(body, ScrollZone::OverlayList);
    let width = body.width.max(24) as usize;
    let line_width = width.saturating_sub(1);
    let header = node.map_or_else(
        || {
            vec![Line::from(Span::styled(
                t!(app::WORKER_GONE),
                text_muted_style(),
            ))]
        },
        |node| inspector_header_lines(state, node, line_width),
    );
    let version = InspectedVersion {
        worker: worker_key.clone(),
        transcript_version: state.streaming.transcript_version,
        width: line_width,
        theme: active_theme(),
    };
    let known = metrics.inspected_worker.take();
    let known = known.filter(|known| known.version == version);
    let work = metrics
        .inspected_worker
        .insert(known.unwrap_or_else(|| InspectedWorker {
            version,
            lines: node.map_or_default(|node| work_lines(state, node, line_width)),
        }));
    let total = header.len() + work.lines.len();
    let view_h = body.height as usize;
    let max_scroll = total.saturating_sub(view_h);
    let clamped = scroll.min(max_scroll);
    let visible: Vec<Line<'static>> = header
        .iter()
        .chain(&work.lines)
        .skip(clamped)
        .take(view_h)
        .cloned()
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

fn work_lines(state: &TuiState, node: &WorkerNode, width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let error = worker_error_detail(node);
    if !error.is_empty() {
        push_notice(&mut lines, &error, width, "×", err_color());
    }
    if !node.warning.is_empty() {
        push_notice(&mut lines, &node.warning, width, "!", warn_color());
    }
    for message in &node.messages {
        push_message(&mut lines, message, &error, width);
    }
    push_live_activity(&mut lines, state, node, width);
    lines
}

fn inspector_header_lines(state: &TuiState, node: &WorkerNode, width: usize) -> Vec<Line<'static>> {
    let (glyph, color) = worker_mark(state, node);
    let in_state = Style::default().fg(color);
    let composition = vec![
        worker_configuration(node, state),
        node.usage.exact_context_label().unwrap_or_default(),
        node.usage.cost_label().unwrap_or_default(),
    ];
    let rows = [
        (
            glyph,
            state_label(state, node),
            in_state.add_modifier(Modifier::BOLD),
        ),
        ("", join_nonempty(composition), text_muted_style()),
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
    let unusual_stop = node.status.unusual_stop(node.stop_reason.as_deref());
    let approval =
        worker_needs_approval(state, node).then(|| t!(app::APPROVAL_REQUIRED).into_owned());
    join_nonempty(
        [
            Some(status),
            approval,
            unusual_stop.map(str::to_owned),
            node.awaited_slot.clone(),
            Some(node.elapsed_label()),
            node.idle_label(),
        ]
        .into_iter()
        .flatten()
        .collect(),
    )
}

fn push_message(
    lines: &mut Vec<Line<'static>>,
    message: &WorkerMessage,
    shown_error: &str,
    width: usize,
) {
    if message.dispatched {
        push_section(lines, t!(app::SECTION_TASK).as_ref());
        push_wrapped(lines, &message.text, width, "  ");
        return;
    }
    let report = message.text.trim();
    let report = report.strip_prefix(shown_error).unwrap_or(report).trim();
    if !report.is_empty() {
        push_section(lines, t!(app::SECTION_REPORT).as_ref());
        push_wrapped(lines, report, width, "  ");
    }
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
        push_section(lines, t!(app::SECTION_ACTIVITY).as_ref());
    }
    if node.earlier_activity > 0 {
        let note = t!(app::EARLIER_NOT_SHOWN, count = node.earlier_activity);
        push_wrapped(lines, &note, width, "  ");
    }
    let tool_rows = tool_rows_by_call(state);
    for item in activity {
        match item {
            WorkerActivity::Tool {
                call_id,
                title,
                status,
            } => match tool_rows.get(scoped_stream_key(&node.session_id, call_id).as_str()) {
                Some(row) => lines.extend(
                    complete_tool_lines(row, width)
                        .into_iter()
                        .map(|rendered| rendered.line),
                ),
                None => lines.push(tool_activity_line(title, status)),
            },
            WorkerActivity::Text { kind, text, .. } => {
                let label = match kind {
                    WorkerTextKind::Thought => app::THINKING,
                    WorkerTextKind::Plan => app::PLAN,
                    WorkerTextKind::Output => {
                        push_wrapped(lines, text, width, "  ");
                        continue;
                    }
                };
                lines.push(Line::styled(format!("  {}", t!(label)), accent_style()));
                push_wrapped(lines, text, width, "    ");
            }
        }
    }
}

fn is_shown_as_report(node: &WorkerNode, item: &WorkerActivity) -> bool {
    matches!(
        item,
        WorkerActivity::Text { kind: WorkerTextKind::Output, text, .. }
            if node.report.contains(text.trim())
    )
}

fn tool_rows_by_call(state: &TuiState) -> HashMap<&str, &TranscriptItem> {
    let rows = state.streaming.transcript.iter();
    rows.filter_map(|item| match item {
        TranscriptItem::Tool { call_id, .. } => Some((call_id.as_str(), item)),
        _ => None,
    })
    .collect()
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
