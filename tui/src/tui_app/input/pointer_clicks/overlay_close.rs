use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::TuiState;
use crate::tui_app::tiers_input::build_fusion_apply;

pub(super) fn close_overlay(state: &mut TuiState) -> UiAction {
    if let Some(Overlay::Connect(connect)) = &state.overlay.overlay
        && connect.first_run
        && connect.configured.is_empty()
    {
        return UiAction::Quit;
    }
    if let Some(Overlay::ModelPicker(mut picker)) = state.overlay.overlay.take() {
        if let Some(return_overlay) = picker.return_overlay.take() {
            state.overlay.overlay = Some(*return_overlay);
        }
        return UiAction::None;
    }
    if matches!(state.overlay.overlay, Some(Overlay::Tiers(_)))
        && let Some(Overlay::Tiers(screen)) = state.overlay.overlay.take()
    {
        if screen.dirty() {
            return UiAction::ApplyFusion(build_fusion_apply(
                &screen,
                state.session.session_connected,
            ));
        }
        return UiAction::None;
    }
    if matches!(state.overlay.overlay, Some(Overlay::Form(_))) {
        state.overlay.form_minimized = true;
    }
    state.overlay.overlay = None;
    UiAction::None
}
