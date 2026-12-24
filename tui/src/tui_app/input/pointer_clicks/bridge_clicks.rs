use rust_i18n::t;

use crate::strings::bridge;
use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::Overlay;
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
        rect.width.saturating_sub(20) as usize,
        col.saturating_sub(rect.x + 16) as usize,
    );
}

pub(super) fn click_bridge_submit(state: &mut TuiState) -> UiAction {
    let Some(Overlay::Bridge(mut ov)) = state.overlay.overlay.take() else {
        return UiAction::None;
    };
    if !ov.inputs_valid() {
        ov.error = t!(bridge::INPUTS_REQUIRED).into_owned();
        state.overlay.overlay = Some(Overlay::Bridge(ov));
        return UiAction::None;
    }
    UiAction::EnableBridge {
        origin: ov.origin.value().trim().to_owned(),
        token: ov.resolved_token(),
    }
}

pub(super) fn click_bridge_secondary(state: &mut TuiState) -> UiAction {
    match state.overlay.overlay.take() {
        Some(Overlay::Bridge(ov)) if ov.enabled => UiAction::DisableBridge,
        Some(Overlay::Bridge(_)) => UiAction::ClearBridge,
        _ => UiAction::None,
    }
}
