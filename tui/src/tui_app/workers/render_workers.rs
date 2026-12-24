use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::state::{TuiState, WorkersFocus};
use crate::tui_app::theme::{
    EMPTY_GUTTER, FOCUS_GUTTER, accent_color, accent_style, row_focus_bg, surface_bg,
    text_faint_color, text_muted_color, text_muted_style,
};
use crate::tui_app::ui_chrome::{HitMap, HitTarget, ScrollZone, render_scrollbar};
use crate::tui_app::worker_display::{
    compact_label, tier_label, worker_actor_label, worker_needs_approval, worker_status_color,
};
use crate::tui_app::worker_tree::{
    WorkerNode, WorkerStatus, first_nonempty_line, worker_error_detail,
};

struct DisplayRow {
    session_id: Option<String>,
    depth: usize,
    primary: bool,
    left: String,
    right: String,
    status: Option<WorkerStatus>,
    selected: bool,
}

pub(crate) fn render_workers(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    hit_map: &mut HitMap,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    hit_map.push_scroll_zone(area, ScrollZone::Workers);
    let header = Rect::new(area.x, area.y, area.width, 1);
    let list_area = Rect::new(
        area.x,
        area.y + 1,
        area.width,
        area.height.saturating_sub(1),
    );
    let title = if state.streaming.workers_focus == WorkersFocus::List {
        t!(app::WORKERS_TITLE_FOCUSED)
    } else {
        t!(app::WORKERS_TITLE)
    };
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(title, text_muted_style().add_modifier(Modifier::BOLD)),
            Span::styled(
                if state.streaming.workers_focus == WorkersFocus::List {
                    t!(app::WORKERS_UNFOCUS_HINT)
                } else {
                    "".into()
                },
                Style::default().fg(text_faint_color()),
            ),
        ])),
        header,
    );
    if state.streaming.workers.is_empty() {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                t!(app::NO_WORKERS),
                Style::default().fg(text_faint_color()),
            ))),
            list_area,
        );
        return;
    }

    let rows = display_rows(state, list_area.height <= 4);
    let view_h = list_area.height as usize;
    let total = rows.len();
    let max_scroll = total.saturating_sub(view_h);
    let mut scroll = state.streaming.workers_scroll.min(max_scroll);
    if state.streaming.workers_focus == WorkersFocus::List
        && let Some(selected) = rows.iter().position(|row| row.primary && row.selected)
    {
        if selected < scroll {
            scroll = selected;
        } else if selected >= scroll.saturating_add(view_h) {
            scroll = selected.saturating_add(1).saturating_sub(view_h.max(1));
        }
    }
    let visible: Vec<(usize, &DisplayRow)> =
        rows.iter().enumerate().skip(scroll).take(view_h).collect();
    let mut lines = Vec::new();
    for (offset, (_, row)) in visible.iter().enumerate() {
        if let Some(session_id) = &row.session_id {
            hit_map.push_target(
                Rect::new(list_area.x, list_area.y + offset as u16, list_area.width, 1),
                HitTarget::WorkerInspector(session_id.clone()),
            );
        }
        lines.push(render_display_row(
            row,
            area.width.saturating_sub(1) as usize,
        ));
    }
    frame.render_widget(
        Paragraph::new(lines),
        Rect::new(
            list_area.x,
            list_area.y,
            list_area.width.saturating_sub(1),
            list_area.height,
        ),
    );
    if let Some(sb) = render_scrollbar(
        frame,
        list_area,
        total,
        view_h,
        scroll,
        state.viewport.active_scrollbar_drag == Some(ScrollZone::Workers),
    ) {
        hit_map.push_scrollbar(ScrollZone::Workers, sb);
    }
}

fn display_rows(state: &TuiState, compact: bool) -> Vec<DisplayRow> {
    let mut rows = Vec::new();
    let lead_right = crate::tui_app::worker_display::active_actor_label(state)
        .unwrap_or_else(|| state.session.harness.clone());
    rows.push(DisplayRow {
        session_id: None,
        depth: 0,
        primary: false,
        left: t!(app::LEAD_LABEL).into_owned(),
        right: compact_label(&lead_right, 30),
        status: None,
        selected: false,
    });
    for key in state.worker_tree_keys() {
        let Some(node) = state.streaming.workers.get(&key) else {
            continue;
        };
        let depth = worker_depth(state, node);
        let elapsed = node.elapsed_label();
        let activity = if worker_needs_approval(state, node) {
            t!(app::APPROVAL_REQUIRED).into_owned()
        } else if node.status == WorkerStatus::Failed {
            let error = worker_error_detail(node);
            if error.is_empty() {
                let report = first_nonempty_line(&node.report);
                if report.is_empty() {
                    node.status.label().into_owned()
                } else {
                    report
                }
            } else {
                first_nonempty_line(&error)
            }
        } else if node.latest_activity_label().is_empty() {
            t!(app::WAITING_FOR_WORK).into_owned()
        } else {
            node.latest_activity_label()
        };
        let usage = node.usage.compact_label();
        let selected = state
            .streaming
            .worker_selected
            .as_ref()
            .is_some_and(|selected| *selected == key);
        let right = elapsed.clone();
        if compact {
            let mut compact_right = node.status.label().into_owned();
            if !elapsed.is_empty() {
                compact_right.push_str(&format!(" {elapsed}"));
            }
            if !usage.is_empty() {
                compact_right.push_str(&format!(" · {usage}"));
            }
            rows.push(DisplayRow {
                session_id: Some(node.session_id.clone()),
                depth,
                primary: true,
                left: format!("{} · {} · {}", tier_label(&node.tier), node.name, activity),
                right: compact_right,
                status: Some(node.status),
                selected,
            });
            continue;
        }
        let actor = worker_actor_label(node, state);
        let name = format!("{} · {}", tier_label(&node.tier), node.name);
        rows.push(DisplayRow {
            session_id: Some(node.session_id.clone()),
            depth,
            primary: true,
            left: name,
            right,
            status: Some(node.status),
            selected,
        });
        if !actor.is_empty() {
            rows.push(DisplayRow {
                session_id: Some(node.session_id.clone()),
                depth,
                primary: false,
                left: actor,
                right: String::new(),
                status: None,
                selected,
            });
        }
        rows.push(DisplayRow {
            session_id: Some(node.session_id.clone()),
            depth,
            primary: false,
            left: activity,
            right: String::new(),
            status: Some(node.status),
            selected,
        });
        if !usage.is_empty() {
            rows.push(DisplayRow {
                session_id: Some(node.session_id.clone()),
                depth,
                primary: false,
                left: usage,
                right: String::new(),
                status: Some(node.status),
                selected,
            });
        }
    }
    rows
}

fn worker_depth(state: &TuiState, node: &WorkerNode) -> usize {
    let mut depth = 1usize;
    let mut parent = node.parent_session_id.as_str();
    for _ in 0..8 {
        let Some(parent_node) = state
            .streaming
            .workers
            .values()
            .find(|worker| worker.session_id == parent)
        else {
            break;
        };
        depth += 1;
        parent = parent_node.parent_session_id.as_str();
    }
    depth.min(4)
}

fn render_display_row(row: &DisplayRow, width: usize) -> Line<'static> {
    let selected = row.selected;
    let bg = if selected {
        row_focus_bg()
    } else {
        surface_bg()
    };
    let gutter = if selected { FOCUS_GUTTER } else { EMPTY_GUTTER };
    let focus_modifier = if selected {
        crate::tui_app::theme::focus_modifier()
    } else {
        Modifier::empty()
    };
    let indent_width = row.depth * 2 + usize::from(row.depth > 0) * 2;
    let mut indent = " ".repeat(row.depth * 2);
    if row.depth > 0 {
        if row.primary {
            indent.push_str("↳ ");
        } else {
            indent.push_str("  ");
        }
    }
    let mut right = if row.right.is_empty() {
        String::new()
    } else {
        format!("  {}", row.right)
    };
    let prefix_width = if row.session_id.is_some() { 2 } else { 0 };
    if width < 2 + indent_width + prefix_width + right.width() + 5 {
        right.clear();
    }
    let available = width
        .saturating_sub(2 + indent_width + prefix_width + right.width() + 1)
        .max(4);
    let mut left = compact_label(&row.left, available);
    if row.primary {
        if let Some(status) = row.status {
            left = format!("{} {}", status.glyph(), left);
        }
    } else if row.session_id.is_some() {
        left = format!("  {left}");
    }
    let color = row.status.map_or(text_muted_color(), worker_status_color);
    let mut spans = vec![
        Span::styled(
            gutter,
            accent_style()
                .bg(bg)
                .add_modifier(Modifier::BOLD | focus_modifier),
        ),
        Span::styled(
            indent,
            Style::default()
                .fg(text_faint_color())
                .bg(bg)
                .add_modifier(focus_modifier),
        ),
        Span::styled(
            left,
            Style::default()
                .fg(if selected { accent_color() } else { color })
                .bg(bg)
                .add_modifier(if row.primary | selected {
                    Modifier::BOLD | focus_modifier
                } else {
                    focus_modifier
                }),
        ),
    ];
    let used: usize = spans.iter().map(|span| span.content.as_ref().width()).sum();
    if used + right.width() < width {
        spans.push(Span::styled(
            " ".repeat(width - used - right.width()),
            Style::default().bg(bg).add_modifier(focus_modifier),
        ));
    }
    if !right.is_empty() {
        spans.push(Span::styled(
            right,
            Style::default()
                .fg(text_muted_color())
                .bg(bg)
                .add_modifier(focus_modifier),
        ));
    }
    Line::from(spans)
}
