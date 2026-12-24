use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::TuiState;
use crate::tui_app::tiers_input::build_fusion_apply;
use crate::tui_app::tiers_state::{TiersRow, TiersSection};
use crate::tui_app::ui_chrome::HitTarget;

pub fn is_tiers_target(target: &HitTarget) -> bool {
    matches!(
        target,
        HitTarget::TiersRow(_) | HitTarget::TiersDropdownOption(_)
    )
}

fn locate_row(
    screen: &crate::tui_app::tiers_state::TiersScreen,
    row: TiersRow,
    has_live: bool,
) -> Option<(TiersSection, usize)> {
    for section in TiersSection::ALL {
        if let Some(index) = screen
            .rows(*section, has_live)
            .iter()
            .position(|r| *r == row)
        {
            return Some((*section, index));
        }
    }
    None
}

pub fn dispatch_tiers_click(state: &mut TuiState, target: HitTarget) -> UiAction {
    let has_live = state.session_connected;
    match target {
        HitTarget::TiersRow(row) => {
            let Some(Overlay::Tiers(screen)) = state.overlay.as_mut() else {
                return UiAction::None;
            };
            if screen.loading || screen.configured.is_empty() {
                return UiAction::None;
            }
            let Some((section, index)) = locate_row(screen, row, has_live) else {
                return UiAction::None;
            };
            if let Some(dropdown) = screen.dropdown {
                let toggling_same =
                    matches!(row, TiersRow::TierHarness(tier) if tier == dropdown.tier);
                screen.dropdown = None;
                if toggling_same {
                    return UiAction::None;
                }
            }
            screen.section = section;
            screen.focused = index;
            match row {
                TiersRow::Mode => {
                    let modes = [
                        acpc_core::TierMode::Solo,
                        acpc_core::TierMode::TwoTier,
                        acpc_core::TierMode::ThreeTier,
                    ];
                    screen.draft.tier_mode =
                        crate::tui_app::tiers_state::step_cycle(&modes, screen.draft.tier_mode, 1);
                    screen.clamp_focus();
                    UiAction::None
                }
                TiersRow::Delegation => {
                    let policies = [
                        acpc_core::DelegationPolicy::Flexible,
                        acpc_core::DelegationPolicy::Coordinator,
                    ];
                    screen.draft.delegation_policy = crate::tui_app::tiers_state::step_cycle(
                        &policies,
                        screen.draft.delegation_policy,
                        1,
                    );
                    UiAction::None
                }
                TiersRow::DelegationTimeout => {
                    screen.draft.delegation_timeout_secs =
                        crate::tui_app::tiers_state::step_delegation_timeout(
                            screen.draft.delegation_timeout_secs,
                            1,
                        );
                    UiAction::None
                }
                TiersRow::TierHarness(tier) => {
                    let current = screen.draft.harness(tier);
                    let selected = screen
                        .configured
                        .iter()
                        .position(|(id, _)| id == current)
                        .unwrap_or(0);
                    screen.dropdown = Some(crate::tui_app::tiers_state::HarnessDropdown {
                        tier,
                        selected,
                        scroll: 0,
                    });
                    UiAction::None
                }
                TiersRow::TierEffort(tier) => {
                    if screen.draft.model(tier).is_empty() {
                        return UiAction::None;
                    }
                    let options = screen.effort_options_for_tier(tier);
                    if options.is_empty() {
                        return UiAction::None;
                    }
                    let mut values: Vec<String> = vec![String::new()];
                    values.extend(options.iter().map(|choice| choice.value.clone()));
                    let current = screen.draft.effort(tier).to_owned();
                    let next = crate::tui_app::tiers_state::step_cycle(
                        &values.iter().map(String::as_str).collect::<Vec<_>>(),
                        current.as_str(),
                        1,
                    );
                    screen.draft.set_effort(tier, next.to_owned());
                    UiAction::None
                }
                TiersRow::DefaultEffort(index) => {
                    let options = screen.effort_options_for_default(index);
                    if options.is_empty() {
                        return UiAction::None;
                    }
                    let Some((id, _)) = screen.configured.get(index) else {
                        return UiAction::None;
                    };
                    let id = id.clone();
                    let mut values: Vec<String> = vec![String::new()];
                    values.extend(options.iter().map(|choice| choice.value.clone()));
                    let current = screen
                        .draft
                        .defaults
                        .get(&id)
                        .map(|default| default.effort.clone())
                        .unwrap_or_default();
                    let next = crate::tui_app::tiers_state::step_cycle(
                        &values.iter().map(String::as_str).collect::<Vec<_>>(),
                        current.as_str(),
                        1,
                    );
                    if let Some(default) = screen.draft.defaults.get_mut(&id) {
                        default.effort = next.to_owned();
                    }
                    UiAction::None
                }
                TiersRow::ProbeModels(index) => {
                    let Some((id, harness)) = screen.configured.get(index) else {
                        return UiAction::None;
                    };
                    UiAction::ProbeHarness {
                        label: id.clone(),
                        harness_id: Some(id.clone()),
                        harness: harness.clone(),
                        in_form: false,
                    }
                }
                TiersRow::Save => UiAction::ApplyFusion(build_fusion_apply(screen, false)),
                TiersRow::SaveApply => UiAction::ApplyFusion(build_fusion_apply(screen, true)),
                TiersRow::TierModel(tier) => {
                    let harness_id = screen.draft.harness(tier).to_owned();
                    if harness_id.is_empty() {
                        return UiAction::None;
                    }
                    open_picker_for_row(state, row)
                }
                TiersRow::DefaultModel(_) => open_picker_for_row(state, row),
            }
        }
        HitTarget::TiersDropdownOption(index) => {
            let Some(Overlay::Tiers(screen)) = state.overlay.as_mut() else {
                return UiAction::None;
            };
            let Some(dropdown) = screen.dropdown else {
                return UiAction::None;
            };
            if let Some(chosen) = screen.configured.get(index).map(|(id, _)| id.clone())
                && screen.draft.harness(dropdown.tier) != chosen
            {
                screen.draft.set_harness(dropdown.tier, chosen);
                screen.draft.set_model(dropdown.tier, String::new());
                screen.draft.set_effort(dropdown.tier, String::new());
            }
            screen.dropdown = None;
            UiAction::None
        }
        _ => UiAction::None,
    }
}

fn open_picker_for_row(state: &mut TuiState, row: TiersRow) -> UiAction {
    let Some(Overlay::Tiers(screen)) = state.overlay.take() else {
        return UiAction::None;
    };
    let picker = match row {
        TiersRow::TierModel(tier) => {
            let harness_id = screen.draft.harness(tier).to_owned();
            if harness_id.is_empty() {
                state.overlay = Some(Overlay::Tiers(screen));
                return UiAction::None;
            }
            crate::tui_app::tiers_input::build_tier_model_picker(&screen, tier, &harness_id)
        }
        TiersRow::DefaultModel(index) => {
            let Some((id, harness)) = screen.configured.get(index) else {
                state.overlay = Some(Overlay::Tiers(screen));
                return UiAction::None;
            };
            crate::tui_app::tiers_input::build_default_model_picker(&screen, index, id, harness)
        }
        _ => {
            state.overlay = Some(Overlay::Tiers(screen));
            return UiAction::None;
        }
    };
    let probe = picker.loading.then(|| picker.harness_id.clone());
    let probe_model = picker.highlighted_model_id();
    let mut picker = picker;
    if probe.is_some() {
        picker.probing_model = probe_model.clone();
    }
    picker.return_overlay = Some(Box::new(Overlay::Tiers(screen)));
    state.overlay = Some(Overlay::ModelPicker(Box::new(picker)));
    probe
        .map(|harness_id| UiAction::ProbeActiveHarnessForPicker {
            harness_id,
            model_id: probe_model,
        })
        .unwrap_or(UiAction::None)
}

pub fn scroll_tiers_focus(state: &mut TuiState, delta: isize) {
    let has_live = state.session_connected;
    if let Some(Overlay::Tiers(screen)) = state.overlay.as_mut() {
        if screen.dropdown.is_some() {
            return;
        }
        let count = screen.rows(screen.section, has_live).len();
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
