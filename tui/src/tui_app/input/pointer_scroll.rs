use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::{RenderMetrics, TuiState};
use crate::tui_app::ui_chrome::ScrollZone;

pub(super) fn scroll_zone_by(
    state: &mut TuiState,
    zone: ScrollZone,
    delta: isize,
    metrics: &RenderMetrics,
) {
    let scrollbar = metrics.hit_map.scrollbar_for_zone(zone);
    let shown_offset = scrollbar.map(|scrollbar| scrollbar.offset);
    let max_scroll = scrollbar.map_or_else(
        || match zone {
            ScrollZone::Transcript => metrics
                .total_lines
                .saturating_sub(metrics.transcript_area.height as usize),
            _ => 0,
        },
        |scrollbar| scrollbar.max_offset,
    );
    let apply = |current: usize| {
        if delta < 0 {
            current.saturating_sub((-delta) as usize)
        } else {
            current.saturating_add(delta as usize).min(max_scroll)
        }
    };
    match zone {
        ScrollZone::Transcript => {
            state.scroll_transcript_by(metrics, delta);
        }
        ScrollZone::Approval => {
            let current = metrics
                .hit_map
                .scrollbar_for_zone(zone)
                .map_or(state.overlay.approvals.scroll, |scrollbar| scrollbar.offset);
            state.overlay.approvals.scroll = apply(current);
        }
        ScrollZone::Form => {
            if let Some(Overlay::Form(form)) = state.overlay.overlay.as_mut()
                && let Some(scrollbar) = metrics.hit_map.scrollbar_for_zone(zone)
            {
                form.scrolled_to = Some(apply(scrollbar.offset));
            }
        }
        ScrollZone::Workers => {
            state.streaming.workers_scroll = apply(state.streaming.workers_scroll);
        }
        ScrollZone::ConnectLeft => {
            if let Some(Overlay::Setup(setup)) = state.overlay.overlay.as_mut() {
                setup.connect.left_scroll = apply(setup.connect.left_scroll);
            }
        }
        ScrollZone::ConnectRight => {
            if let Some(Overlay::Setup(setup)) = state.overlay.overlay.as_mut() {
                setup.connect.right_scroll = apply(setup.connect.right_scroll);
            }
        }
        ScrollZone::Tiers => {
            crate::tui_app::pointer_tiers_clicks::scroll_tiers_focus(state, delta.signum());
        }
        ScrollZone::OverlayList => match state.overlay.overlay.as_mut() {
            Some(
                Overlay::Help { scroll }
                | Overlay::ModePicker { scroll, .. }
                | Overlay::Sessions { scroll, .. }
                | Overlay::WorkerInspector { scroll, .. },
            ) => {
                *scroll = apply(*scroll);
            }
            Some(Overlay::SideQuestion(view)) => view.scroll = apply(view.scroll),
            Some(Overlay::ModelPicker(picker)) => {
                picker.scroll = apply(picker.scroll);
            }
            Some(Overlay::Board(view)) => {
                if let Some(bar) = scrollbar {
                    view.scroll_to(apply(bar.offset), bar.max_offset);
                }
            }
            Some(Overlay::Research(view)) => {
                view.scroll = apply(shown_offset.unwrap_or(view.scroll));
                view.follows_selection = false;
            }
            Some(Overlay::Tree(view)) => {
                view.scroll = apply(shown_offset.unwrap_or(view.scroll));
                view.follows_selection = false;
            }
            _ => {}
        },
    }
}

pub(super) fn set_zone_scroll(
    state: &mut TuiState,
    zone: ScrollZone,
    offset: usize,
    max_offset: usize,
) {
    let clamped = offset.min(max_offset);
    match zone {
        ScrollZone::Transcript => {
            state.viewport.scroll_top = clamped;
            state.viewport.follow_tail = clamped >= max_offset;
        }
        ScrollZone::Approval => state.overlay.approvals.scroll = clamped,
        ScrollZone::Form => {
            if let Some(Overlay::Form(form)) = state.overlay.overlay.as_mut() {
                form.scrolled_to = Some(clamped);
            }
        }
        ScrollZone::Workers => state.streaming.workers_scroll = clamped,
        ScrollZone::ConnectLeft => {
            if let Some(Overlay::Setup(setup)) = state.overlay.overlay.as_mut() {
                setup.connect.left_scroll = clamped;
            }
        }
        ScrollZone::ConnectRight => {
            if let Some(Overlay::Setup(setup)) = state.overlay.overlay.as_mut() {
                setup.connect.right_scroll = clamped;
            }
        }
        ScrollZone::Tiers => {
            if let Some(Overlay::Setup(setup)) = state.overlay.overlay.as_mut() {
                setup.tiers.scroll = clamped;
                setup.tiers.follow_focus = false;
            }
        }
        ScrollZone::OverlayList => match state.overlay.overlay.as_mut() {
            Some(
                Overlay::Help { scroll }
                | Overlay::ModePicker { scroll, .. }
                | Overlay::Sessions { scroll, .. }
                | Overlay::WorkerInspector { scroll, .. },
            ) => {
                *scroll = clamped;
            }
            Some(Overlay::SideQuestion(view)) => view.scroll = clamped,
            Some(Overlay::ModelPicker(picker)) => {
                picker.scroll = clamped;
            }
            Some(Overlay::Board(view)) => view.scroll_to(clamped, max_offset),
            Some(Overlay::Research(view)) => {
                view.scroll = clamped;
                view.follows_selection = false;
            }
            Some(Overlay::Tree(view)) => {
                view.scroll = clamped;
                view.follows_selection = false;
            }
            _ => {}
        },
    }
}

pub(super) fn point_in_transcript(col: u16, row: u16, metrics: &RenderMetrics) -> bool {
    let area = metrics.transcript_area;
    area.height > 0
        && !metrics.transcript_cache.lines.is_empty()
        && row >= area.y
        && row < area.y + area.height
        && col >= area.x
        && col < area.x + area.width
}

pub(super) fn transcript_pos(col: u16, row: u16, metrics: &RenderMetrics) -> (usize, usize) {
    let area = metrics.transcript_area;
    let clamped_row = row.clamp(area.y, area.y + area.height.saturating_sub(1));
    let clamped_col = col.clamp(area.x, area.x + area.width.saturating_sub(1));
    let rel_row = clamped_row.saturating_sub(area.y) as usize;
    let abs_line =
        (metrics.start_line + rel_row).min(metrics.transcript_cache.lines.len().saturating_sub(1));
    (abs_line, clamped_col.saturating_sub(area.x) as usize)
}

pub(super) fn update_selection(
    state: &mut TuiState,
    col: u16,
    row: u16,
    metrics: &RenderMetrics,
    finish: bool,
) {
    if state.viewport.drag_selection.is_some() && !metrics.transcript_cache.lines.is_empty() {
        let (line, c) = transcript_pos(col, row, metrics);
        if let Some(sel) = state.viewport.drag_selection.as_mut() {
            if finish {
                sel.finish(line, c);
            } else {
                sel.update(line, c);
            }
        }
    } else if let Some(sel) = state.viewport.screen_selection.as_mut() {
        if finish {
            sel.finish(row, col);
        } else {
            sel.update(row, col);
        }
    }
}
