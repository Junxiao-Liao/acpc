use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::TuiState;
use crate::tui_app::tiers_input::{activate_tiers_row, step_row_value};
use crate::tui_app::tiers_state::{TiersRow, TiersScreen};
use crate::tui_app::ui_chrome::HitTarget;

pub(crate) fn is_tiers_target(target: &HitTarget) -> bool {
    matches!(
        target,
        HitTarget::TiersRow(_) | HitTarget::TiersStep(..) | HitTarget::TiersDropdownOption(_)
    )
}

pub(crate) fn dispatch_tiers_click(state: &mut TuiState, target: &HitTarget) -> UiAction {
    match target {
        HitTarget::TiersRow(row) => click_tiers_row(state, *row),
        HitTarget::TiersStep(row, delta) => {
            if let Some(screen) = focus_clicked_row(state, *row) {
                step_row_value(screen, *row, *delta);
            }
            UiAction::None
        }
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
    let shows_every_choice = matches!(row, TiersRow::Mode | TiersRow::Delegation);
    if focus_clicked_row(state, row).is_none() || shows_every_choice {
        return UiAction::None;
    }
    let Some(Overlay::Tiers(screen)) = state.overlay.overlay.take() else {
        return UiAction::None;
    };
    activate_tiers_row(state, screen, row)
}

fn focus_clicked_row(state: &mut TuiState, row: TiersRow) -> Option<&mut TiersScreen> {
    let Some(Overlay::Tiers(screen)) = state.overlay.overlay.as_mut() else {
        return None;
    };
    if screen.loading || !screen.rows().contains(&row) {
        return None;
    }
    if let Some(dropdown) = screen.dropdown.take()
        && row == TiersRow::TierHarness(dropdown.slot)
    {
        return None;
    }
    screen.focused = row;
    Some(screen)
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
