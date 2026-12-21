use crate::tui_app::setup_input::build_fusion_apply;

use crossterm::event::{KeyCode, KeyEvent};

use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::{SetupScreen, TierDropdown, TierRow};
use crate::tui_app::setup_form_input::step_tier_row;

pub(crate) fn handle_tiers_step_key(setup: &mut SetupScreen, key: KeyEvent) -> UiAction {
    if setup.configured.is_empty() {
        return UiAction::None;
    }
    let names: Vec<String> = setup.configured.iter().map(|(id, _)| id.clone()).collect();
    if let Some(mut dd) = setup.tier_dropdown {
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                dd.selected = dd.selected.saturating_sub(1);
                if dd.selected < dd.scroll {
                    dd.scroll = dd.selected;
                }
                setup.tier_dropdown = Some(dd);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if dd.selected + 1 < names.len() {
                    dd.selected += 1;
                }
                setup.tier_dropdown = Some(dd);
            }
            KeyCode::Enter | KeyCode::Char(' ') => {
                if let Some(chosen) = names.get(dd.selected).cloned() {
                    setup.set_harness_for_tier_row(dd.row, chosen);
                }
                setup.tier_dropdown = None;
            }
            KeyCode::Left => {
                setup.tier_dropdown = None;
                step_tier_row(setup, &names, dd.row, -1);
            }
            KeyCode::Right => {
                setup.tier_dropdown = None;
                step_tier_row(setup, &names, dd.row, 1);
            }
            _ => {}
        }
        return UiAction::None;
    }

    let rows = setup.tier_rows();
    let count = rows.len();
    let focused = rows[setup.tier_focused.min(count.saturating_sub(1))];
    match key.code {
        KeyCode::Up | KeyCode::Char('k') => {
            setup.tier_focused = (setup.tier_focused + count - 1) % count;
            UiAction::None
        }
        KeyCode::Down | KeyCode::Char('j') => {
            setup.tier_focused = (setup.tier_focused + 1) % count;
            UiAction::None
        }
        KeyCode::PageDown => {
            setup.tier_focused = (setup.tier_focused + 4).min(count.saturating_sub(1));
            UiAction::None
        }
        KeyCode::PageUp => {
            setup.tier_focused = setup.tier_focused.saturating_sub(4);
            UiAction::None
        }
        KeyCode::Home => {
            setup.tier_focused = 0;
            UiAction::None
        }
        KeyCode::End => {
            setup.tier_focused = count.saturating_sub(1);
            UiAction::None
        }
        KeyCode::Left | KeyCode::Right => {
            if matches!(focused, TierRow::SaveDefaults | TierRow::ApplySession) {
                let other = if focused == TierRow::SaveDefaults {
                    TierRow::ApplySession
                } else {
                    TierRow::SaveDefaults
                };
                if let Some(index) = rows.iter().position(|row| *row == other) {
                    setup.tier_focused = index;
                }
            } else {
                let delta = if key.code == KeyCode::Left { -1 } else { 1 };
                step_tier_row(setup, &names, focused, delta);
            }
            UiAction::None
        }
        KeyCode::Char(' ') | KeyCode::Enter => match focused {
            TierRow::Mode => {
                step_tier_row(setup, &names, TierRow::Mode, 1);
                UiAction::None
            }
            TierRow::LeadHarness | TierRow::MiddleHarness | TierRow::WorkerHarness => {
                open_tier_dropdown(setup, focused);
                UiAction::None
            }
            TierRow::DelegationPolicy => {
                step_tier_row(setup, &names, focused, 1);
                UiAction::None
            }
            TierRow::SaveDefaults | TierRow::ApplySession => {
                UiAction::ApplyFusion(build_fusion_apply(setup, focused == TierRow::SaveDefaults))
            }
        },
        _ => UiAction::None,
    }
}

pub(crate) fn open_tier_dropdown(setup: &mut SetupScreen, row: TierRow) {
    let current = setup.harness_for_tier_row(row).unwrap_or("");
    let selected = setup
        .configured
        .iter()
        .position(|(id, _)| id == current)
        .unwrap_or(0);
    setup.tier_dropdown = Some(TierDropdown {
        row,
        selected,
        scroll: 0,
    });
}
