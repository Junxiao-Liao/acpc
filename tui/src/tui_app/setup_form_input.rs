use acpc_core::{DelegationPolicy, TierMode};
use crossterm::event::{KeyCode, KeyEvent};

use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::{ModelPickerState, SetupScreen, TierRow};
use crate::tui_app::setup_input::open_model_picker_for_setup_row;

fn move_model_selection(setup: &mut SetupScreen, delta: isize, total: usize) {
    setup.model_selected = if delta < 0 {
        setup.model_selected.saturating_sub(delta.unsigned_abs())
    } else {
        setup
            .model_selected
            .saturating_add(delta as usize)
            .min(total.saturating_sub(1))
    };
    if setup.model_selected < setup.model_scroll {
        setup.model_scroll = setup.model_selected;
    }
    let visible = 8;
    if setup.model_selected >= setup.model_scroll + visible {
        setup.model_scroll = setup.model_selected + 1 - visible;
    }
}

pub fn handle_models_step_key(
    setup: &mut SetupScreen,
    key: KeyEvent,
    open_picker: &mut Option<ModelPickerState>,
) -> UiAction {
    let total = setup.model_rows_count();
    if total == 0 {
        return UiAction::None;
    }
    match key.code {
        KeyCode::Up => {
            setup.model_selected = setup.model_selected.saturating_sub(1);
            if setup.model_selected < setup.model_scroll {
                setup.model_scroll = setup.model_selected;
            }
            UiAction::None
        }
        KeyCode::Down => {
            move_model_selection(setup, 1, total);
            UiAction::None
        }
        KeyCode::PageDown => {
            move_model_selection(setup, 8, total);
            UiAction::None
        }
        KeyCode::PageUp => {
            move_model_selection(setup, -8, total);
            UiAction::None
        }
        KeyCode::Home => {
            setup.model_selected = 0;
            setup.model_scroll = 0;
            UiAction::None
        }
        KeyCode::End => {
            setup.model_selected = total.saturating_sub(1);
            setup.model_scroll = setup.model_selected.saturating_sub(7);
            UiAction::None
        }
        KeyCode::Char('p') | KeyCode::Char('t') => {
            if let Some((id, harness)) = setup.configured.get(setup.model_selected) {
                return UiAction::ProbeHarness {
                    label: id.clone(),
                    harness_id: Some(id.clone()),
                    harness: harness.clone(),
                    in_form: false,
                };
            }
            UiAction::None
        }
        KeyCode::Backspace | KeyCode::Delete => {
            if let Some((id, _)) = setup.configured.get(setup.model_selected) {
                return UiAction::SetHarnessDefaultModel {
                    id: id.clone(),
                    model_id: None,
                    effort: None,
                };
            }
            let tier_offset = setup.model_selected.saturating_sub(setup.configured.len());
            match (setup.tier_mode, tier_offset) {
                (_, 0) => {
                    setup.lead_model.clear();
                    setup.lead_effort.clear();
                }
                (TierMode::ThreeTier, 1) => {
                    setup.middle_model.clear();
                    setup.middle_effort.clear();
                }
                (TierMode::ThreeTier, 2) | (TierMode::TwoTier, 1) => {
                    setup.worker_model.clear();
                    setup.worker_effort.clear();
                }
                _ => {}
            }
            UiAction::None
        }
        KeyCode::Enter => {
            *open_picker = open_model_picker_for_setup_row(setup, setup.model_selected);
            UiAction::None
        }
        _ => UiAction::None,
    }
}

pub fn step_tier_row(setup: &mut SetupScreen, names: &[String], row: TierRow, delta: isize) {
    match row {
        TierRow::Mode => {
            setup.tier_mode = match (setup.tier_mode, delta >= 0) {
                (TierMode::Solo, true) => TierMode::TwoTier,
                (TierMode::TwoTier, true) => TierMode::ThreeTier,
                (TierMode::ThreeTier, true) => TierMode::Solo,
                (TierMode::Solo, false) => TierMode::ThreeTier,
                (TierMode::TwoTier, false) => TierMode::Solo,
                (TierMode::ThreeTier, false) => TierMode::TwoTier,
            };
            setup.tier_dropdown = None;
            setup.clamp_selections();
        }
        TierRow::LeadHarness => cycle_str(names, &mut setup.lead_harness, delta),
        TierRow::MiddleHarness => cycle_str(names, &mut setup.middle_harness, delta),
        TierRow::WorkerHarness => cycle_str(names, &mut setup.worker_harness, delta),
        TierRow::DelegationPolicy => {
            setup.delegation_policy = match setup.delegation_policy {
                DelegationPolicy::Flexible => DelegationPolicy::Coordinator,
                DelegationPolicy::Coordinator => DelegationPolicy::Flexible,
            };
        }
        _ => {}
    }
}

pub fn cycle_str(list: &[String], current: &mut String, delta: isize) {
    if list.is_empty() {
        return;
    }
    let idx = list.iter().position(|id| id == current).unwrap_or(0);
    let next = if delta >= 0 {
        (idx + 1) % list.len()
    } else {
        (idx + list.len() - 1) % list.len()
    };
    *current = list[next].clone();
}
