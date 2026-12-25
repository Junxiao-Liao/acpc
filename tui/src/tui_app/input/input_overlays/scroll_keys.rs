use crossterm::event::KeyCode;

use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::{RenderMetrics, TuiState};
use crate::tui_app::ui_chrome::ScrollZone;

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

pub(super) fn scroll_text_overlay(scroll: &mut usize, code: KeyCode, metrics: &RenderMetrics) {
    let Some(bar) = metrics.hit_map.scrollbar_for_zone(ScrollZone::OverlayList) else {
        *scroll = 0;
        return;
    };
    let page = bar.viewport_items.saturating_sub(1).max(1);
    let current = (*scroll).min(bar.max_offset);
    *scroll = match code {
        KeyCode::Up => current.saturating_sub(1),
        KeyCode::Down => current.saturating_add(1),
        KeyCode::PageUp => current.saturating_sub(page),
        KeyCode::PageDown => current.saturating_add(page),
        KeyCode::Home => 0,
        KeyCode::End => bar.max_offset,
        _ => current,
    }
    .min(bar.max_offset);
}
