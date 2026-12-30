use crate::tui_app::bridge_dock::{BRIDGE_VALUE_OFFSET, bridge_input_width};
use crate::tui_app::bridge_overlay::{BridgeButton, BridgeField, BridgeSlot};
use crate::tui_app::input::UiAction;
use crate::tui_app::input::input_overlays::press_bridge_button;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::{RenderMetrics, TuiState};
use crate::tui_app::ui_chrome::HitTarget;

pub(super) fn click_bridge_field(
    state: &mut TuiState,
    field: BridgeField,
    metrics: &RenderMetrics,
    col: u16,
) {
    let Some(Overlay::Bridge(ov)) = state.overlay.overlay.as_mut() else {
        return;
    };
    ov.focus(BridgeSlot::Field(field));
    let Some(rect) = metrics.hit_map.area_of(&HitTarget::BridgeField(field)) else {
        return;
    };
    ov.input_mut(field).move_cursor_to_visual_col(
        bridge_input_width(rect.width),
        usize::from(col.saturating_sub(rect.x + BRIDGE_VALUE_OFFSET)),
    );
}

pub(super) fn click_bridge_button(state: &mut TuiState, button: BridgeButton) -> UiAction {
    let Some(Overlay::Bridge(ov)) = state.overlay.overlay.as_mut() else {
        return UiAction::None;
    };
    if ov.pending_forget {
        return UiAction::None;
    }
    ov.focus(BridgeSlot::Button(button));
    let mut keep_overlay = true;
    let action = press_bridge_button(ov, button, &mut keep_overlay);
    if !keep_overlay {
        state.overlay.overlay = None;
    }
    action
}
