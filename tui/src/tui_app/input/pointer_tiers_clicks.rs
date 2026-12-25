use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::TuiState;
use crate::tui_app::tiers_input::activate_tiers_row;
use crate::tui_app::tiers_state::TiersRow;
use crate::tui_app::ui_chrome::HitTarget;

pub(crate) fn is_tiers_target(target: &HitTarget) -> bool {
    matches!(
        target,
        HitTarget::TiersRow(_) | HitTarget::TiersDropdownOption(_)
    )
}

pub(crate) fn dispatch_tiers_click(state: &mut TuiState, target: &HitTarget) -> UiAction {
    match target {
        HitTarget::TiersRow(row) => click_tiers_row(state, *row),
        HitTarget::TiersDropdownOption(index) => {
            if let Some(Overlay::Tiers(screen)) = state.overlay.overlay.as_mut() {
                screen.pick_dropdown_option(*index);
            }
            UiAction::None
        }
        _ => UiAction::None,
    }
}

fn click_tiers_row(state: &mut TuiState, row: TiersRow) -> UiAction {
    let Some(Overlay::Tiers(screen)) = state.overlay.overlay.as_mut() else {
        return UiAction::None;
    };
    if screen.loading || screen.configured.is_empty() {
        return UiAction::None;
    }
    if !screen.rows().contains(&row) {
        return UiAction::None;
    }
    if let Some(dropdown) = screen.dropdown.take()
        && row == TiersRow::TierHarness(dropdown.slot)
    {
        return UiAction::None;
    }
    screen.focused = row;
    let Some(Overlay::Tiers(screen)) = state.overlay.overlay.take() else {
        return UiAction::None;
    };
    activate_tiers_row(state, screen, row)
}

pub(crate) fn scroll_tiers_focus(state: &mut TuiState, delta: isize) {
    if let Some(Overlay::Tiers(screen)) = state.overlay.overlay.as_mut() {
        if screen.dropdown.is_some() {
            screen.move_dropdown(delta);
        } else {
            screen.move_focus(delta);
        }
    }
}
