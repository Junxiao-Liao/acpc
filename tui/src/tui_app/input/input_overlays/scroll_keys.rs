use crossterm::event::KeyCode;

use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::render_overlays::help_lines;
use crate::tui_app::render_worker_inspector::worker_inspector_line_count;
use crate::tui_app::state::{RenderMetrics, TuiState};
use crate::tui_app::ui_chrome::ScrollZone;
use crate::tui_app::worker_tree::WorkerKey;

pub(super) fn page_form(state: &mut TuiState, code: KeyCode, metrics: &RenderMetrics) -> bool {
    let Some(Overlay::Form(form)) = state.overlay.overlay.as_mut() else {
        return false;
    };
    let pages = match code {
        KeyCode::PageUp => -1,
        KeyCode::PageDown => 1,
        _ => return false,
    };
    if let Some(scrollbar) = metrics.hit_map.scrollbar_for_zone(ScrollZone::Form) {
        let page = pages * scrollbar.viewport_items.saturating_sub(1).max(1) as isize;
        form.scrolled_to = Some(
            scrollbar
                .offset
                .saturating_add_signed(page)
                .min(scrollbar.max_offset),
        );
    }
    true
}

pub(super) fn handle_help_key(
    scroll: &mut usize,
    code: KeyCode,
    metrics: &RenderMetrics,
    keep_overlay: &mut bool,
) {
    if code == KeyCode::Enter {
        *keep_overlay = false;
        return;
    }
    scroll_text_overlay(scroll, code, metrics, || help_lines().len());
}

pub(super) fn handle_worker_inspector_key(
    state: &TuiState,
    worker: &WorkerKey,
    scroll: &mut usize,
    code: KeyCode,
    metrics: &RenderMetrics,
) {
    scroll_text_overlay(scroll, code, metrics, || {
        let width = usize::from(metrics.screen_area.width).max(24);
        worker_inspector_line_count(state, worker, width)
    });
}

fn scroll_text_overlay(
    scroll: &mut usize,
    code: KeyCode,
    metrics: &RenderMetrics,
    count_lines: impl FnOnce() -> usize,
) {
    let viewport = usize::from(metrics.screen_area.height.saturating_sub(4)).max(1);
    let last_offset = count_lines().saturating_sub(viewport);
    let current = (*scroll).min(last_offset);
    *scroll = match code {
        KeyCode::Up => current.saturating_sub(1),
        KeyCode::Down => current.saturating_add(1).min(last_offset),
        KeyCode::PageUp => current.saturating_sub(8),
        KeyCode::PageDown => current.saturating_add(8).min(last_offset),
        KeyCode::Home => 0,
        KeyCode::End => last_offset,
        _ => current,
    };
}
