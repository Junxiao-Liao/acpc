use crate::tui_app::input::UiAction;
use crate::tui_app::input::input_overlays::submit_bridge;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::render_docks_misc::{BRIDGE_VALUE_OFFSET, bridge_input_width};
use crate::tui_app::state::{RenderMetrics, TuiState};
use crate::tui_app::ui_chrome::HitTarget;

pub(super) fn click_bridge_field(
    state: &mut TuiState,
    idx: usize,
    metrics: &RenderMetrics,
    col: u16,
) {
    let Some(Overlay::Bridge(ov)) = state.overlay.overlay.as_mut() else {
        return;
    };
    ov.focused = idx;
    let Some(rect) = metrics
        .hit_map
        .rect_for_target(&HitTarget::BridgeField(idx))
    else {
        return;
    };
    let input = if idx == 0 {
        &mut ov.origin
    } else {
        &mut ov.token
    };
    input.move_cursor_to_visual_col(
        bridge_input_width(rect.width),
        usize::from(col.saturating_sub(rect.x + BRIDGE_VALUE_OFFSET)),
    );
}

pub(super) fn click_bridge_submit(state: &mut TuiState) -> UiAction {
    let Some(Overlay::Bridge(ov)) = state.overlay.overlay.as_mut() else {
        return UiAction::None;
    };
    let action = submit_bridge(ov);
    if !matches!(action, UiAction::None) {
        state.overlay.overlay = None;
    }
    action
}

pub(super) fn click_bridge_secondary(state: &mut TuiState) -> UiAction {
    match state.overlay.overlay.take() {
        Some(Overlay::Bridge(ov)) if ov.enabled => UiAction::DisableBridge,
        Some(Overlay::Bridge(_)) => UiAction::ClearBridge,
        _ => UiAction::None,
    }
}
