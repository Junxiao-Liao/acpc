use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::markdown::wrap_source_plain;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    accent_style, err_color, ok_color, text_faint_color, text_muted_color, text_muted_style,
    text_strong_style, tool_color, warn_color,
};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, ScrollZone, render_screen_chrome, render_scrollbar,
};
use crate::tui_app::worker_display::{tier_label, worker_configuration, worker_status_color};
use crate::tui_app::worker_tree::{
    WorkerActivity, WorkerKey, WorkerNode, WorkerTextKind, worker_error_detail,
};

pub fn render_worker_inspector(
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
    let title = state
        .streaming.workers
        .get(worker_key)
        .map(|node| format!("{} · {} ", tier_label(&node.tier), node.name))
        .unwrap_or_else(|| t!(app::WORKER_UNAVAILABLE_TITLE).into_owned());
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
    let lines = state
        .streaming.workers
        .get(worker_key)
        .map(|node| inspector_lines(state, node, width))
        .unwrap_or_else(|| {
            vec![Line::from(Span::styled(
                t!(app::WORKER_GONE),
                text_muted_style(),
            ))]
        });
    let total = lines.len();
    let view_h = body.height as usize;
    let max_scroll = total.saturating_sub(view_h);
    let clamped = scroll.min(max_scroll);
    let visible: Vec<Line<'static>> = lines.into_iter().skip(clamped).take(view_h).collect();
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

pub fn worker_inspector_line_count(
    state: &TuiState,
    worker_key: &WorkerKey,
    width: usize,
) -> usize {
    state
        .streaming.workers
        .get(worker_key)
        .map(|node| inspector_lines(state, node, width).len())
        .unwrap_or(1)
}

fn inspector_lines(state: &TuiState, node: &WorkerNode, width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let status_color = worker_status_color(node.status);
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
    for chunk in wrap_source_plain(&header, width.saturating_sub(2).max(12)) {
        lines.push(Line::from(Span::styled(
            chunk,
            text_strong_style().add_modifier(Modifier::BOLD),
        )));
    }
    let mut meta = vec![t!(app::META_STATUS, value = node.status.label()).into_owned()];
    if let Some(reason) = &node.stop_reason {
        meta.push(t!(app::META_STOP, reason = reason).into_owned());
    }
    let elapsed = node.elapsed_label();
    if !elapsed.is_empty() {
        meta.push(t!(app::META_ELAPSED, elapsed = elapsed).into_owned());
    }
    if !node.cwd.is_empty() {
        meta.push(t!(app::META_CWD, cwd = node.cwd).into_owned());
    }
    for (index, chunk) in wrap_source_plain(&meta.join(" · "), width.saturating_sub(4).max(12))
        .into_iter()
        .enumerate()
    {
        let prefix = if index == 0 { "  ● " } else { "    " };
        lines.push(Line::from(vec![
            Span::styled(prefix, Style::default().fg(status_color)),
            Span::styled(chunk, text_muted_style()),
        ]));
    }
    let error = worker_error_detail(node);
    if !error.is_empty() {
        push_notice(&mut lines, &error, width, "×", err_color());
    }
    if !node.warning.is_empty() {
        push_notice(&mut lines, &node.warning, width, "!", warn_color());
    }
    lines.push(Line::raw(""));
    push_section(&mut lines, t!(app::SECTION_TASK).as_ref());
    if node.task.is_empty() {
        lines.push(muted_line(t!(app::NO_TASK).as_ref()));
    } else {
        push_wrapped(&mut lines, &node.task, width, "  ");
    }
    lines.push(Line::raw(""));
    push_section(&mut lines, t!(app::SECTION_TIMELINE).as_ref());
    if node.messages.is_empty() {
        lines.push(muted_line(t!(app::NO_MESSAGES).as_ref()));
    } else {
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
            push_wrapped(&mut lines, &message.text, width, "    ");
        }
    }
    lines.push(Line::raw(""));
    push_section(&mut lines, t!(app::SECTION_LIVE_ACTIVITY).as_ref());
    if node.activity.is_empty() {
        lines.push(muted_line(t!(app::NO_ACTIVITY).as_ref()));
    } else {
        for item in &node.activity {
            match item {
                WorkerActivity::Tool { title, status, .. } => {
                    let (glyph, color) = match status.as_str() {
                        "completed" | "done" | "ok" => ("✓", ok_color()),
                        "failed" | "error" => ("×", err_color()),
                        "cancelled" => ("⊘", warn_color()),
                        "waiting" | "pending" | "queued" => ("◌", text_muted_color()),
                        _ => ("●", tool_color()),
                    };
                    lines.push(Line::from(vec![
                        Span::styled(format!("  {glyph} "), Style::default().fg(color)),
                        Span::styled(title.clone(), text_muted_style()),
                        Span::styled(
                            format!("  [{status}]"),
                            Style::default().fg(text_faint_color()),
                        ),
                    ]));
                }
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
                    push_wrapped(&mut lines, text, width, "    ");
                }
            }
        }
    }
    lines.push(Line::raw(""));
    push_section(&mut lines, t!(app::SECTION_REPORT).as_ref());
    if node.report.is_empty() {
        lines.push(muted_line(t!(app::NO_REPORT).as_ref()));
    } else {
        push_wrapped(&mut lines, &node.report, width, "  ");
    }
    lines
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
        for (index, chunk) in wrap_source_plain(raw, body_width).into_iter().enumerate() {
            let prefix = if index == 0 {
                format!("  {glyph} ")
            } else {
                "    ".to_owned()
            };
            lines.push(Line::from(vec![
                Span::styled(prefix, Style::default().fg(color)),
                Span::styled(chunk, Style::default().fg(color)),
            ]));
        }
    }
}

fn push_section(lines: &mut Vec<Line<'static>>, title: &str) {
    lines.push(Line::from(Span::styled(
        title.to_owned(),
        accent_style().add_modifier(Modifier::BOLD),
    )));
}

fn push_wrapped(lines: &mut Vec<Line<'static>>, text: &str, width: usize, prefix: &str) {
    let body_width = width.saturating_sub(prefix.len()).max(12);
    for raw in text.lines() {
        for chunk in wrap_source_plain(raw, body_width) {
            lines.push(Line::from(vec![
                Span::styled(prefix.to_owned(), Style::default().fg(text_faint_color())),
                Span::styled(chunk, text_muted_style()),
            ]));
        }
    }
}

fn muted_line(text: &str) -> Line<'static> {
    Line::from(Span::styled(text.to_owned(), text_muted_style()))
}
