use std::borrow::Cow;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::markdown::{wrap_name, wrap_segments, wrap_words};
use crate::tui_app::render::truncate_width;
use crate::tui_app::state::{TuiState, WorkersFocus};
use crate::tui_app::theme::{
    EMPTY_GUTTER, FOCUS_GUTTER, accent_color, accent_style, row_focus_bg, surface_bg,
    text_faint_color, text_muted_color, text_muted_style,
};
use crate::tui_app::ui_chrome::{HitMap, HitTarget, ScrollZone, render_scrollbar};
use crate::tui_app::worker_display::{
    active_actor_label, compact_label, join_nonempty, worker_actor_label, worker_mark,
    worker_needs_approval,
};
use crate::tui_app::worker_tree::{WorkerNode, first_nonempty_line, worker_error_detail};
use crate::worker_status::WorkerStatus;

struct DisplayRow {
    session_id: Option<String>,
    depth: usize,
    glyph: Option<&'static str>,
    bold: bool,
    left: String,
    right: String,
    color: Color,
    selected: bool,
}

const LINES_PER_TEXT: usize = 2;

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
    frame.render_widget(
        Paragraph::new(title_line(
            state,
            area.width as usize,
            list_area.height == 0,
        )),
        header,
    );
    let row_width = area.width.saturating_sub(1) as usize;
    let rows = display_rows(state, row_width, list_area.height <= 4);
    let view_h = list_area.height as usize;
    let total = rows.len();
    let scroll = scroll_showing_selection(state, &rows, view_h);
    let mut lines = Vec::new();
    for (row, y) in rows.iter().skip(scroll).take(view_h).zip(list_area.y..) {
        if let Some(session_id) = &row.session_id {
            hit_map.push_target(
                Rect::new(list_area.x, y, list_area.width, 1),
                HitTarget::WorkerInspector(session_id.clone()),
            );
        }
        lines.push(render_display_row(row, row_width));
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

fn scroll_showing_selection(state: &TuiState, rows: &[DisplayRow], view_h: usize) -> usize {
    let scroll = state
        .streaming
        .workers_scroll
        .min(rows.len().saturating_sub(view_h));
    let first = rows.iter().position(|row| row.selected);
    let last = rows.iter().rposition(|row| row.selected);
    match (first, last) {
        (Some(first), Some(last)) if state.streaming.workers_focus == WorkersFocus::List => scroll
            .max(last.saturating_add(1).saturating_sub(view_h))
            .min(first),
        _ => scroll,
    }
}

fn title_line(state: &TuiState, width: usize, list_is_hidden: bool) -> Line<'static> {
    let focused = state.streaming.workers_focus == WorkersFocus::List;
    let (gutter, style) = if focused {
        (" ▸ ", accent_style())
    } else {
        (" ", text_muted_style())
    };
    let title = format!("{gutter}{}", t!(app::WORKERS_TITLE));
    let room = width.saturating_sub(title.width());
    let details = if focused {
        let hints = [t!(app::WORKERS_ENTER_HINT), t!(app::WORKERS_ESC_HINT)];
        selected_worker_name(state)
            .filter(|_| list_is_hidden)
            .map(|name| truncate_width(name, room.saturating_sub(2)))
            .into_iter()
            .chain(hints.map(Cow::into_owned))
            .collect()
    } else {
        state_counts(state)
    };
    let details = details.into_iter().fold(String::new(), |line, detail| {
        let separator = if line.is_empty() { "  " } else { " · " };
        if line.width() + separator.width() + detail.width() <= room {
            line + separator + &detail
        } else {
            line
        }
    });
    Line::from(vec![
        Span::styled(title, style.add_modifier(Modifier::BOLD)),
        Span::styled(details, Style::default().fg(text_faint_color())),
    ])
}

fn selected_worker_name(state: &TuiState) -> Option<&str> {
    let key = state.streaming.worker_selected.as_ref()?;
    state
        .streaming
        .workers
        .get(key)
        .map(|node| node.name.as_str())
}

fn state_counts(state: &TuiState) -> Vec<String> {
    let workers = || state.streaming.workers.values();
    let need_approval = workers()
        .filter(|node| worker_needs_approval(state, node))
        .count();
    let approvals = (need_approval > 0)
        .then(|| t!(app::WORKERS_NEED_APPROVAL, count = need_approval).into_owned());
    let states = [
        WorkerStatus::Failed,
        WorkerStatus::Running,
        WorkerStatus::Queued,
        WorkerStatus::Waiting,
        WorkerStatus::Cancelled,
        WorkerStatus::Done,
    ]
    .into_iter()
    .filter_map(|status| {
        let count = workers()
            .filter(|node| node.status == status && !worker_needs_approval(state, node))
            .count();
        (count > 0)
            .then(|| t!(app::WORKERS_IN_STATE, count = count, state = status.label()).into_owned())
    });
    approvals.into_iter().chain(states).collect()
}

fn display_rows(state: &TuiState, width: usize, compact: bool) -> Vec<DisplayRow> {
    let lead_right = active_actor_label(state).unwrap_or_else(|| state.session.harness.clone());
    let lead_left = t!(app::LEAD_LABEL).into_owned();
    let lead_room = width.saturating_sub(lead_left.width() + 7);
    let lead = (!compact).then(|| DisplayRow {
        session_id: None,
        depth: 0,
        glyph: None,
        bold: false,
        right: compact_label(&lead_right, lead_room),
        left: lead_left,
        color: text_muted_color(),
        selected: false,
    });
    let workers = state.workers_by_urgency().into_iter().flat_map(|key| {
        let selected = state.streaming.workers_focus == WorkersFocus::List
            && state.streaming.worker_selected.as_ref() == Some(&key);
        match state.streaming.workers.get(&key) {
            Some(node) if compact => vec![compact_worker_row(state, node, selected)],
            Some(node) => worker_rows(state, node, selected, width),
            None => Vec::new(),
        }
    });
    lead.into_iter().chain(workers).collect()
}

fn time_or_state(node: &WorkerNode) -> String {
    Some(node.elapsed_label())
        .filter(|elapsed| !elapsed.is_empty())
        .unwrap_or_else(|| node.status.label().into_owned())
}

fn worker_activity_text(state: &TuiState, node: &WorkerNode) -> String {
    if worker_needs_approval(state, node) {
        return t!(app::APPROVAL_REQUIRED).into_owned();
    }
    if node.status == WorkerStatus::Failed {
        let error = worker_error_detail(node);
        if !error.is_empty() {
            return first_nonempty_line(&error);
        }
        let report = first_nonempty_line(&node.report);
        return if report.is_empty() {
            node.status.label().into_owned()
        } else {
            report
        };
    }
    node.awaited_slot
        .clone()
        .unwrap_or_else(|| node.latest_activity_label())
}

fn compact_worker_row(state: &TuiState, node: &WorkerNode, selected: bool) -> DisplayRow {
    let right = join_nonempty(vec![
        time_or_state(node),
        node.usage.context_label().unwrap_or_default(),
        node.usage.cost_label().unwrap_or_default(),
    ]);
    let (glyph, color) = worker_mark(state, node);
    DisplayRow {
        session_id: Some(node.session_id.clone()),
        depth: worker_depth(state, node).saturating_sub(1),
        glyph: Some(glyph),
        bold: true,
        left: join_nonempty(vec![node.name.clone(), worker_activity_text(state, node)]),
        right,
        color,
        selected,
    }
}

fn worker_rows(
    state: &TuiState,
    node: &WorkerNode,
    selected: bool,
    width: usize,
) -> Vec<DisplayRow> {
    let depth = worker_depth(state, node);
    let text_width = width.saturating_sub(indent_width(depth) + 5).max(8);
    let time = time_or_state(node);
    let (glyph, color) = worker_mark(state, node);
    let row = |left: String, color: Color| DisplayRow {
        session_id: Some(node.session_id.clone()),
        depth,
        glyph: None,
        bold: false,
        left,
        right: String::new(),
        color,
        selected,
    };
    let name_width = text_width.saturating_sub(time.width() + 2).max(8);
    let name = within_lines(wrap_name(&node.name, name_width), name_width)
        .into_iter()
        .enumerate()
        .map(|(index, left)| DisplayRow {
            glyph: (index == 0).then_some(glyph),
            bold: true,
            right: if index == 0 {
                time.clone()
            } else {
                String::new()
            },
            ..row(left, color)
        });
    let actor = worker_actor_label(node, state);
    let slot = node.awaited_slot.as_deref().unwrap_or_default();
    let actor = Some(actor).filter(|actor| !slot.starts_with(actor.as_str()));
    let context = node.usage.context_label().unwrap_or_default();
    let cost = node.usage.cost_label().unwrap_or_default();
    let composition = [actor.as_deref().unwrap_or_default(), &context, &cost];
    let activity = worker_activity_text(state, node);
    let activity = match node.status {
        WorkerStatus::Done | WorkerStatus::Cancelled => Vec::new(),
        WorkerStatus::Failed => {
            let words = wrap_words(&activity, text_width).into_iter();
            within_lines(words.map(|line| line.text).collect(), text_width)
        }
        WorkerStatus::Queued => within_lines(wrap_name(&activity, text_width), text_width),
        _ => vec![compact_label(&activity, text_width)],
    };
    let details = within_lines(wrap_segments(composition, text_width), text_width)
        .into_iter()
        .map(|left| row(left, text_muted_color()))
        .chain(activity.into_iter().map(|left| row(left, color)))
        .filter(|row| !row.left.is_empty());
    name.chain(details).collect()
}

fn within_lines(mut lines: Vec<String>, width: usize) -> Vec<String> {
    if lines.len() > LINES_PER_TEXT {
        let rest = lines
            .split_off(LINES_PER_TEXT - 1)
            .into_iter()
            .reduce(|text, line| {
                let gap = if text.ends_with(['/', '-', '_']) {
                    ""
                } else {
                    " "
                };
                text + gap + &line
            });
        lines.extend(rest.map(|rest| truncate_width(&rest, width)));
    }
    lines
}

fn indent_width(depth: usize) -> usize {
    depth * 2 + usize::from(depth > 0) * 2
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
    let gutter = if selected && row.glyph.is_some() {
        FOCUS_GUTTER
    } else {
        EMPTY_GUTTER
    };
    let focus_modifier = if selected {
        crate::tui_app::theme::focus_modifier()
    } else {
        Modifier::empty()
    };
    let indent_width = indent_width(row.depth);
    let mut indent = " ".repeat(row.depth * 2);
    if row.depth > 0 {
        if row.glyph.is_some() {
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
    let left = compact_label(&row.left, available);
    let mark = match row.glyph {
        Some(glyph) => format!("{glyph} "),
        None => " ".repeat(prefix_width),
    };
    let weight = if row.bold {
        Modifier::BOLD | focus_modifier
    } else {
        focus_modifier
    };
    let in_color = |color: Color| Style::default().fg(color).bg(bg).add_modifier(weight);
    let name_color = if selected && row.bold {
        accent_color()
    } else {
        row.color
    };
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
        Span::styled(mark, in_color(row.color)),
        Span::styled(left, in_color(name_color)),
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
