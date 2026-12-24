pub(crate) use super::tiers_picker_build::{build_default_model_picker, build_tier_model_picker};
use acpc_core::{DEFAULT_MODEL_EFFORT_KEY, DelegationPolicy, TierMode};
use acpc_protocol::orchestration::Tier;
use crossterm::event::{KeyCode, KeyEvent};

use crate::tui_app::input::{FusionApply, UiAction};
use crate::tui_app::overlay_state::{ModelPickerState, Overlay, non_empty};
use crate::tui_app::state::TuiState;
use crate::tui_app::tiers_state::{
    HarnessDropdown, TiersRow, TiersScreen, step_cycle, step_delegation_timeout,
};

fn build_fusion_apply(screen: &TiersScreen, apply_to_session: bool) -> FusionApply {
    let draft = &screen.draft;
    let harness_defaults = screen
        .configured
        .iter()
        .filter_map(|(id, harness)| {
            let draft_default = draft.defaults.get(id)?;
            let current_model = harness.default_model().unwrap_or_default();
            let current_effort = screen
                .harness_model_efforts
                .get(id)
                .and_then(|efforts| {
                    efforts
                        .get(current_model)
                        .or_else(|| efforts.get(DEFAULT_MODEL_EFFORT_KEY))
                })
                .cloned()
                .unwrap_or_default();
            if draft_default.model == current_model && draft_default.effort == current_effort {
                return None;
            }
            Some((
                id.clone(),
                non_empty(&draft_default.model),
                Some(draft_default.effort.trim().to_owned()),
            ))
        })
        .collect();
    let lead_model = non_empty(&draft.lead_model);
    let middle_model = (draft.tier_mode == TierMode::ThreeTier)
        .then(|| non_empty(&draft.middle_model))
        .flatten();
    let worker_model = (draft.tier_mode != TierMode::Solo)
        .then(|| non_empty(&draft.worker_model))
        .flatten();
    FusionApply {
        tier_mode: draft.tier_mode,
        lead_harness: draft.lead_harness.clone(),
        lead_effort: Some(draft.lead_effort.trim().to_owned()),
        lead_model,
        middle_harness: (draft.tier_mode == TierMode::ThreeTier)
            .then(|| draft.middle_harness.clone()),
        middle_effort: (draft.tier_mode == TierMode::ThreeTier)
            .then(|| draft.middle_effort.trim().to_owned()),
        middle_model,
        worker_harness: (draft.tier_mode != TierMode::Solo).then(|| draft.worker_harness.clone()),
        worker_effort: (draft.tier_mode != TierMode::Solo)
            .then(|| draft.worker_effort.trim().to_owned()),
        worker_model,
        delegation_policy: draft.delegation_policy,
        delegation_timeout_secs: draft.delegation_timeout_secs,
        allow_automated_workers: draft.tier_mode != TierMode::Solo,
        harness_defaults,
        apply_to_session,
    }
}

pub(crate) fn apply_unsaved_tiers(screen: &TiersScreen, apply_to_session: bool) -> UiAction {
    if screen.dirty() {
        UiAction::ApplyFusion(build_fusion_apply(screen, apply_to_session))
    } else {
        UiAction::None
    }
}

pub(crate) fn handle_tiers_key(state: &mut TuiState, key: KeyEvent) -> UiAction {
    let Some(Overlay::Tiers(mut screen)) = state.overlay.overlay.take() else {
        return UiAction::None;
    };
    if key.code == KeyCode::Esc {
        if !screen.loading && state.cancel_pending_op() {
            state.overlay.overlay = Some(Overlay::Tiers(screen));
            return UiAction::None;
        }
        if screen.dropdown.take().is_some() {
            state.overlay.overlay = Some(Overlay::Tiers(screen));
            return UiAction::None;
        }
        return apply_unsaved_tiers(&screen, state.session.session_connected);
    }

    if let Some(dropdown) = screen.dropdown {
        handle_dropdown_key(&mut screen, dropdown, key);
        state.overlay.overlay = Some(Overlay::Tiers(screen));
        return UiAction::None;
    }

    if screen.configured.is_empty() {
        state.overlay.overlay = Some(Overlay::Tiers(screen));
        return UiAction::None;
    }

    let rows = screen.rows();
    let last = rows.len().saturating_sub(1);
    let Some(&focused) = rows.get(screen.focused.min(last)) else {
        state.overlay.overlay = Some(Overlay::Tiers(screen));
        return UiAction::None;
    };
    screen.focused = screen.focused.min(last);

    match key.code {
        KeyCode::Up => {
            screen.focused = screen.focused.saturating_sub(1);
        }
        KeyCode::Down => {
            screen.focused = (screen.focused + 1).min(last);
        }
        KeyCode::PageUp => {
            screen.focused = screen.focused.saturating_sub(8);
        }
        KeyCode::PageDown => {
            screen.focused = (screen.focused + 8).min(last);
        }
        KeyCode::Home => {
            screen.focused = 0;
        }
        KeyCode::End => {
            screen.focused = last;
        }
        KeyCode::Left => {
            step_row_value(&mut screen, focused, -1);
        }
        KeyCode::Right => {
            step_row_value(&mut screen, focused, 1);
        }
        KeyCode::Enter | KeyCode::Char(' ') => {
            return activate_tiers_row(state, screen, focused);
        }
        _ => {}
    }
    state.overlay.overlay = Some(Overlay::Tiers(screen));
    UiAction::None
}

pub(crate) fn activate_tiers_row(
    state: &mut TuiState,
    mut screen: Box<TiersScreen>,
    row: TiersRow,
) -> UiAction {
    match activate_row(&mut screen, row) {
        TiersRowOutcome::None => {
            state.overlay.overlay = Some(Overlay::Tiers(screen));
            UiAction::None
        }
        TiersRowOutcome::Action(action) => {
            state.overlay.overlay = Some(Overlay::Tiers(screen));
            action
        }
        TiersRowOutcome::Picker(picker) => open_tiers_model_picker(state, screen, picker),
    }
}

fn open_tiers_model_picker(
    state: &mut TuiState,
    screen: Box<TiersScreen>,
    mut picker: ModelPickerState,
) -> UiAction {
    let action = if picker.loading {
        let model_id = picker.highlighted_model_id();
        picker.probing_model = model_id.clone();
        UiAction::ProbeActiveHarnessForPicker {
            harness_id: picker.harness_id.clone(),
            model_id,
        }
    } else {
        UiAction::None
    };
    picker.return_overlay = Some(Box::new(Overlay::Tiers(screen)));
    state.overlay.overlay = Some(Overlay::ModelPicker(Box::new(picker)));
    action
}

enum TiersRowOutcome {
    None,
    Action(UiAction),
    Picker(ModelPickerState),
}

fn handle_dropdown_key(screen: &mut TiersScreen, dropdown: HarnessDropdown, key: KeyEvent) {
    let names: Vec<String> = screen.configured.iter().map(|(id, _)| id.clone()).collect();
    let mut dropdown = dropdown;
    match key.code {
        KeyCode::Up => {
            dropdown.selected = dropdown.selected.saturating_sub(1);
            if dropdown.selected < dropdown.scroll {
                dropdown.scroll = dropdown.selected;
            }
            screen.dropdown = Some(dropdown);
        }
        KeyCode::Down => {
            if dropdown.selected + 1 < names.len() {
                dropdown.selected += 1;
            }
            screen.dropdown = Some(dropdown);
        }
        KeyCode::Home => {
            dropdown.selected = 0;
            dropdown.scroll = 0;
            screen.dropdown = Some(dropdown);
        }
        KeyCode::End => {
            dropdown.selected = names.len().saturating_sub(1);
            screen.dropdown = Some(dropdown);
        }
        KeyCode::Enter | KeyCode::Char(' ') => {
            if let Some(chosen) = names.get(dropdown.selected).cloned() {
                set_tier_harness(screen, dropdown.tier, chosen);
            }
            screen.dropdown = None;
        }
        KeyCode::Left => {
            screen.dropdown = None;
            step_tier_harness(screen, dropdown.tier, -1);
        }
        KeyCode::Right => {
            screen.dropdown = None;
            step_tier_harness(screen, dropdown.tier, 1);
        }
        _ => {}
    }
}

pub(crate) fn set_tier_harness(screen: &mut TiersScreen, tier: Tier, harness_id: String) {
    if screen.draft.harness(tier) == harness_id {
        return;
    }
    screen.draft.set_harness(tier, harness_id);
    screen.draft.set_model(tier, String::new());
    screen.draft.set_effort(tier, String::new());
}

pub(crate) fn step_tier_harness(screen: &mut TiersScreen, tier: Tier, delta: isize) {
    let names: Vec<String> = screen.configured.iter().map(|(id, _)| id.clone()).collect();
    if names.is_empty() {
        return;
    }
    let current = screen.draft.harness(tier).to_owned();
    let next = step_cycle(
        &names.iter().map(String::as_str).collect::<Vec<_>>(),
        current.as_str(),
        delta,
    );
    set_tier_harness(screen, tier, next.to_owned());
}

fn step_row_value(screen: &mut TiersScreen, row: TiersRow, delta: isize) {
    match row {
        TiersRow::Mode => {
            let modes = [TierMode::Solo, TierMode::TwoTier, TierMode::ThreeTier];
            screen.draft.tier_mode = step_cycle(&modes, screen.draft.tier_mode, delta);
            screen.clamp_focus();
        }
        TiersRow::Delegation => {
            let policies = [DelegationPolicy::Flexible, DelegationPolicy::Coordinator];
            screen.draft.delegation_policy =
                step_cycle(&policies, screen.draft.delegation_policy, delta);
        }
        TiersRow::DelegationTimeout => {
            screen.draft.delegation_timeout_secs =
                step_delegation_timeout(screen.draft.delegation_timeout_secs, delta);
        }
        TiersRow::TierHarness(tier) => {
            step_tier_harness(screen, tier, delta);
        }
        TiersRow::TierEffort(tier) => {
            let options = screen.effort_options_for_tier(tier);
            if options.is_empty() {
                return;
            }
            let mut values: Vec<String> = vec![String::new()];
            values.extend(options.iter().map(|choice| choice.value.clone()));
            let current = screen.draft.effort(tier).to_owned();
            let next = step_cycle(
                &values.iter().map(String::as_str).collect::<Vec<_>>(),
                current.as_str(),
                delta,
            );
            screen.draft.set_effort(tier, next.to_owned());
        }
        TiersRow::DefaultEffort(index) => {
            let options = screen.effort_options_for_default(index);
            if options.is_empty() {
                return;
            }
            let Some((id, _)) = screen.configured.get(index).map(|(id, h)| (id.clone(), h)) else {
                return;
            };
            let mut values: Vec<String> = vec![String::new()];
            values.extend(options.iter().map(|choice| choice.value.clone()));
            let current = screen
                .draft
                .defaults
                .get(&id)
                .map_or_default(|default| default.effort.clone());
            let next = step_cycle(
                &values.iter().map(String::as_str).collect::<Vec<_>>(),
                current.as_str(),
                delta,
            );
            if let Some(default) = screen.draft.defaults.get_mut(&id) {
                default.effort = next.to_owned();
            }
        }
        _ => {}
    }
}

fn activate_row(screen: &mut TiersScreen, row: TiersRow) -> TiersRowOutcome {
    match row {
        TiersRow::Mode => {
            let modes = [TierMode::Solo, TierMode::TwoTier, TierMode::ThreeTier];
            screen.draft.tier_mode = step_cycle(&modes, screen.draft.tier_mode, 1);
            screen.clamp_focus();
            TiersRowOutcome::None
        }
        TiersRow::Delegation => {
            let policies = [DelegationPolicy::Flexible, DelegationPolicy::Coordinator];
            screen.draft.delegation_policy =
                step_cycle(&policies, screen.draft.delegation_policy, 1);
            TiersRowOutcome::None
        }
        TiersRow::DelegationTimeout => {
            screen.draft.delegation_timeout_secs =
                step_delegation_timeout(screen.draft.delegation_timeout_secs, 1);
            TiersRowOutcome::None
        }
        TiersRow::TierHarness(tier) => {
            let current = screen.draft.harness(tier);
            let selected = screen
                .configured
                .iter()
                .position(|(id, _)| id == current)
                .unwrap_or(0);
            screen.dropdown = Some(HarnessDropdown {
                tier,
                selected,
                scroll: 0,
            });
            TiersRowOutcome::None
        }
        TiersRow::TierModel(tier) => {
            let harness_id = screen.draft.harness(tier).to_owned();
            if harness_id.is_empty() {
                return TiersRowOutcome::None;
            }
            let picker = build_tier_model_picker(screen, tier, &harness_id);
            TiersRowOutcome::Picker(picker)
        }
        TiersRow::TierEffort(_) => {
            step_row_value(screen, row, 1);
            TiersRowOutcome::None
        }
        TiersRow::DefaultModel(index) => {
            let Some((id, harness)) = screen.configured.get(index) else {
                return TiersRowOutcome::None;
            };
            let picker = build_default_model_picker(screen, index, id, harness);
            TiersRowOutcome::Picker(picker)
        }
        TiersRow::DefaultEffort(index) => {
            step_row_value(screen, TiersRow::DefaultEffort(index), 1);
            TiersRowOutcome::None
        }
        TiersRow::ProbeModels(index) => {
            let Some((id, harness)) = screen.configured.get(index) else {
                return TiersRowOutcome::None;
            };
            TiersRowOutcome::Action(UiAction::ProbeHarness {
                label: id.clone(),
                harness_id: Some(id.clone()),
                harness: harness.clone(),
                in_form: false,
            })
        }
    }
}
