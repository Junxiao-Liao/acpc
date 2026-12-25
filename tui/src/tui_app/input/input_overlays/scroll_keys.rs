use crossterm::event::KeyCode;

use crate::tui_app::form_state::FormLayout;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::render_overlays::help_lines;
use crate::tui_app::render_worker_inspector::worker_inspector_line_count;
use crate::tui_app::state::{RenderMetrics, TuiState};
use crate::tui_app::ui_chrome::ScrollZone;
use crate::tui_app::worker_tree::WorkerKey;

pub(super) fn page_question_form(
    state: &mut TuiState,
    code: KeyCode,
    metrics: &RenderMetrics,
) -> bool {
    if !matches!(code, KeyCode::PageUp | KeyCode::PageDown) {
        return false;
    }
    let Some(Overlay::Form(form)) = state.overlay.overlay.as_mut() else {
        return false;
    };
    let FormLayout::Questions(qform) = &mut form.layout else {
        return false;
    };
    let (max_scroll, viewport, current) = metrics
        .hit_map
        .scrollbar_for_zone(ScrollZone::Form)
        .map_or((0, 1, qform.scroll), |scrollbar| {
            (
                scrollbar.max_offset,
                scrollbar.viewport_items,
                scrollbar.offset,
            )
        });
    let page = viewport.saturating_sub(1).max(1);
    qform.scroll = if code == KeyCode::PageUp {
        current.saturating_sub(page)
    } else {
        current.saturating_add(page).min(max_scroll)
    };
    qform.follow_focus = false;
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
