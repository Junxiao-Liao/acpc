use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::tui_app::markdown::wrap_source_plain;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    accent_style, err_color, ok_color, text_faint_color, text_muted_color, text_muted_style,
    text_strong_style, tool_color, warn_color,
};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, ScrollZone, render_screen_chrome, render_scrollbar,
};
use crate::tui_app::worker_display::{
    compact_label, tier_label, worker_configuration, worker_status_color,
};
use crate::tui_app::worker_tree::{WorkerActivity, WorkerKey, WorkerNode, WorkerTextKind};

pub fn render_worker_inspector(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    worker_key: &WorkerKey,
    scroll: usize,
    hit_map: &mut HitMap,
) {
    let hints = [
        ("↑↓/Wheel", "scroll", None),
        ("Esc", "back", Some(HitTarget::CloseOverlay)),
    ];
    let title = state
        .workers
        .get(worker_key)
        .map(|node| format!("{} · {} ", tier_label(&node.tier), node.name))
        .unwrap_or_else(|| "Worker unavailable ".to_owned());
    let right_spans = vec![Span::styled(title, accent_style())];
    let body = render_screen_chrome(
        frame,
        area,
        &["acpc", "Workers", "Inspector"],
        right_spans,
        &hints,
        hit_map,
    );
    hit_map.push_scroll_zone(body, ScrollZone::OverlayList);
    let width = body.width.max(24) as usize;
    let lines = state
        .workers
        .get(worker_key)
        .map(|node| inspector_lines(state, node, width))
        .unwrap_or_else(|| {
            vec![Line::from(Span::styled(
                "This worker is no longer available in the current session.",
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
        state.active_scrollbar_drag == Some(ScrollZone::OverlayList),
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
        .workers
        .get(worker_key)
        .map(|node| inspector_lines(state, node, width).len())
        .unwrap_or(1)
}

fn inspector_lines(state: &TuiState, node: &WorkerNode, width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let status_color = worker_status_color(node.status);
    let usage = if node.usage.label().is_empty() {
        "no usage reported".to_owned()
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
    lines.push(Line::from(Span::styled(
        compact_label(&header, width.saturating_sub(2)),
        text_strong_style().add_modifier(Modifier::BOLD),
    )));
    let mut meta = vec![format!("status {}", node.status.label())];
    if let Some(reason) = &node.stop_reason {
        meta.push(format!("stop {reason}"));
    }
    let elapsed = node.elapsed_label();
    if !elapsed.is_empty() {
        meta.push(format!("elapsed {elapsed}"));
    }
    if !node.cwd.is_empty() {
        meta.push(format!("cwd {}", node.cwd));
    }
    lines.push(Line::from(vec![
        Span::styled("  ● ", Style::default().fg(status_color)),
        Span::styled(meta.join(" · "), text_muted_style()),
    ]));
    lines.push(Line::raw(""));
    push_section(&mut lines, "Task");
    if node.task.is_empty() {
        lines.push(muted_line("  No dispatched task recorded."));
    } else {
        push_wrapped(&mut lines, &node.task, width, "  ");
    }
    lines.push(Line::raw(""));
    push_section(&mut lines, "Timeline");
    if node.messages.is_empty() {
        lines.push(muted_line("  No dispatch or report messages recorded."));
    } else {
        for message in &node.messages {
            let (arrow, label, color) = if message.dispatched {
                ("→", "Dispatched", tool_color())
            } else {
                ("←", "Reported", ok_color())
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
    push_section(&mut lines, "Live activity");
    if node.activity.is_empty() {
        lines.push(muted_line("  No streamed worker activity recorded."));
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
                        WorkerTextKind::Thought => "thinking",
                        WorkerTextKind::Output => "output",
                        WorkerTextKind::Plan => "plan",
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
    push_section(&mut lines, "Report");
    if node.report.is_empty() {
        lines.push(muted_line("  No final report yet."));
    } else {
        push_wrapped(&mut lines, &node.report, width, "  ");
    }
    lines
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
