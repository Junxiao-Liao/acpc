use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::TuiState;
use crate::tui_app::tiers_input::{activate_tiers_row, set_tier_harness};
use crate::tui_app::tiers_state::TiersRow;
use crate::tui_app::ui_chrome::HitTarget;

pub(crate) fn is_tiers_target(target: &HitTarget) -> bool {
    matches!(
        target,
        HitTarget::TiersRow(_) | HitTarget::TiersDropdownOption(_)
    )
}

fn locate_row(screen: &crate::tui_app::tiers_state::TiersScreen, row: TiersRow) -> Option<usize> {
    screen.rows().iter().position(|r| *r == row)
}

pub(crate) fn dispatch_tiers_click(state: &mut TuiState, target: &HitTarget) -> UiAction {
    match target {
        HitTarget::TiersRow(row) => click_tiers_row(state, *row),
        HitTarget::TiersDropdownOption(index) => {
            choose_dropdown_harness(state, *index);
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
    let Some(index) = locate_row(screen, row) else {
        return UiAction::None;
    };
    if let Some(dropdown) = screen.dropdown.take()
        && row == TiersRow::TierHarness(dropdown.tier)
    {
        return UiAction::None;
    }
    screen.focused = index;
    let Some(Overlay::Tiers(screen)) = state.overlay.overlay.take() else {
        return UiAction::None;
    };
    activate_tiers_row(state, screen, row)
}

fn choose_dropdown_harness(state: &mut TuiState, index: usize) {
    let Some(Overlay::Tiers(screen)) = state.overlay.overlay.as_mut() else {
        return;
    };
    let Some(dropdown) = screen.dropdown.take() else {
        return;
    };
    if let Some(chosen) = screen.configured.get(index).map(|(id, _)| id.clone()) {
        set_tier_harness(screen, dropdown.tier, chosen);
    }
}

pub(crate) fn scroll_tiers_focus(state: &mut TuiState, delta: isize) {
    if let Some(Overlay::Tiers(screen)) = state.overlay.overlay.as_mut() {
        if screen.dropdown.is_some() {
            return;
        }
        let count = screen.rows().len();
        if count == 0 {
            return;
        }
        screen.focused = if delta < 0 {
            screen.focused.saturating_sub(delta.unsigned_abs())
        } else {
            (screen.focused + delta as usize).min(count - 1)
        };
    }
}
