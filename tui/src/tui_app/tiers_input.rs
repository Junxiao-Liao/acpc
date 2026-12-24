use acpc_core::{DEFAULT_MODEL_EFFORT_KEY, DelegationPolicy, TierMode};
use acpc_protocol::orchestration::Tier;
use crossterm::event::{KeyCode, KeyEvent};

use rust_i18n::t;

use crate::strings::tiers;
use crate::tui_app::input::{FusionApply, UiAction};
use crate::tui_app::overlay_state::{ModelPickerState, ModelPickerTarget, Overlay, non_empty};
use crate::tui_app::state::TuiState;
use crate::tui_app::text_input::TextInput;
use crate::tui_app::tiers_state::{
    HarnessDropdown, TiersRow, TiersScreen, step_cycle, step_delegation_timeout,
};

pub fn build_fusion_apply(screen: &TiersScreen, apply_to_session: bool) -> FusionApply {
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
                non_empty(&draft_default.effort),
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
        lead_effort: non_empty(&draft.lead_effort),
        lead_model,
        middle_harness: (draft.tier_mode == TierMode::ThreeTier)
            .then(|| draft.middle_harness.clone()),
        middle_effort: (draft.tier_mode == TierMode::ThreeTier)
            .then(|| non_empty(&draft.middle_effort))
            .flatten(),
        middle_model,
        worker_harness: (draft.tier_mode != TierMode::Solo).then(|| draft.worker_harness.clone()),
        worker_effort: (draft.tier_mode != TierMode::Solo)
            .then(|| non_empty(&draft.worker_effort))
            .flatten(),
        worker_model,
        delegation_policy: draft.delegation_policy,
        delegation_timeout_secs: draft.delegation_timeout_secs,
        allow_automated_workers: draft.tier_mode != TierMode::Solo,
        harness_defaults,
        apply_to_session,
    }
}

pub fn handle_tiers_key(state: &mut TuiState, key: KeyEvent) -> UiAction {
    let Some(Overlay::Tiers(mut screen)) = state.overlay.take() else {
        return UiAction::None;
    };
    let has_live = state.session_connected;

    if screen.pending_discard {
        match key.code {
            KeyCode::Enter => {
                return UiAction::None;
            }
            KeyCode::Esc => {
                screen.pending_discard = false;
                screen.status.clear();
                screen.status_is_error = false;
                state.overlay = Some(Overlay::Tiers(screen));
                return UiAction::None;
            }
            _ => {
                state.overlay = Some(Overlay::Tiers(screen));
                return UiAction::None;
            }
        }
    }

    if key.code == KeyCode::Esc {
        if !screen.loading && state.cancel_pending_op() {
            state.overlay = Some(Overlay::Tiers(screen));
            return UiAction::None;
        }
        if screen.dropdown.take().is_some() {
            state.overlay = Some(Overlay::Tiers(screen));
            return UiAction::None;
        }
        if screen.dirty() {
            screen.pending_discard = true;
            screen.status = t!(tiers::DISCARD_UNSAVED).into_owned();
            screen.status_is_error = true;
            state.overlay = Some(Overlay::Tiers(screen));
            return UiAction::None;
        }
        return UiAction::None;
    }

    if let Some(dropdown) = screen.dropdown {
        handle_dropdown_key(&mut screen, dropdown, key);
        state.overlay = Some(Overlay::Tiers(screen));
        return UiAction::None;
    }

    if screen.configured.is_empty() {
        state.overlay = Some(Overlay::Tiers(screen));
        return UiAction::None;
    }

    match key.code {
        KeyCode::Tab => {
            screen.section = screen.section.next();
            screen.focused = 0;
            screen.clamp_focus_for(has_live);
            state.overlay = Some(Overlay::Tiers(screen));
            return UiAction::None;
        }
        KeyCode::BackTab => {
            screen.section = screen.section.previous();
            screen.focused = 0;
            screen.clamp_focus_for(has_live);
            state.overlay = Some(Overlay::Tiers(screen));
            return UiAction::None;
        }
        _ => {}
    }

    let rows = screen.rows(screen.section, has_live);
    if rows.is_empty() {
        state.overlay = Some(Overlay::Tiers(screen));
        return UiAction::None;
    }
    let count = rows.len();
    screen.focused = screen.focused.min(count - 1);
    let focused = rows[screen.focused];

    match key.code {
        KeyCode::Up => {
            screen.focused = screen.focused.saturating_sub(1);
        }
        KeyCode::Down => {
            screen.focused = (screen.focused + 1).min(count - 1);
        }
        KeyCode::PageUp => {
            screen.focused = screen.focused.saturating_sub(8);
        }
        KeyCode::PageDown => {
            screen.focused = (screen.focused + 8).min(count - 1);
        }
        KeyCode::Home => {
            screen.focused = 0;
        }
        KeyCode::End => {
            screen.focused = count - 1;
        }
        KeyCode::Left => {
            step_row_value(&mut screen, focused, -1, &rows);
        }
        KeyCode::Right => {
            step_row_value(&mut screen, focused, 1, &rows);
        }
        KeyCode::Enter | KeyCode::Char(' ') => {
            let action = activate_row(&mut screen, focused, has_live);
            if let TiersKeyOutcome::Picker(picker) = action {
                let probe = picker.loading.then(|| picker.harness_id.clone());
                let probe_model = picker.highlighted_model_id();
                let mut picker = picker;
                if probe.is_some() {
                    picker.probing_model = probe_model.clone();
                }
                picker.return_overlay = Some(Box::new(Overlay::Tiers(screen)));
                state.overlay = Some(Overlay::ModelPicker(Box::new(picker)));
                return probe
                    .map(|harness_id| UiAction::ProbeActiveHarnessForPicker {
                        harness_id,
                        model_id: probe_model,
                    })
                    .unwrap_or(UiAction::None);
            }
            if let TiersKeyOutcome::Action(action) = action {
                state.overlay = Some(Overlay::Tiers(screen));
                return action;
            }
        }
        _ => {}
    }
    state.overlay = Some(Overlay::Tiers(screen));
    UiAction::None
}

pub enum TiersKeyOutcome {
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

fn set_tier_harness(screen: &mut TiersScreen, tier: Tier, harness_id: String) {
    if screen.draft.harness(tier) == harness_id {
        return;
    }
    screen.draft.set_harness(tier, harness_id);
    screen.draft.set_model(tier, String::new());
    screen.draft.set_effort(tier, String::new());
}

pub fn step_tier_harness(screen: &mut TiersScreen, tier: Tier, delta: isize) {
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

fn step_row_value(screen: &mut TiersScreen, row: TiersRow, delta: isize, rows: &[TiersRow]) {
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
                .map(|default| default.effort.clone())
                .unwrap_or_default();
            let next = step_cycle(
                &values.iter().map(String::as_str).collect::<Vec<_>>(),
                current.as_str(),
                delta,
            );
            if let Some(default) = screen.draft.defaults.get_mut(&id) {
                default.effort = next.to_owned();
            }
        }
        TiersRow::Save | TiersRow::SaveApply
            if rows.contains(&TiersRow::Save) && rows.contains(&TiersRow::SaveApply) =>
        {
            screen.focused = if row == TiersRow::Save {
                rows.iter().position(|r| *r == TiersRow::SaveApply).unwrap()
            } else {
                rows.iter().position(|r| *r == TiersRow::Save).unwrap()
            };
        }
        TiersRow::Save | TiersRow::SaveApply => {}
        _ => {}
    }
}

fn activate_row(screen: &mut TiersScreen, row: TiersRow, has_live: bool) -> TiersKeyOutcome {
    match row {
        TiersRow::Mode => {
            let modes = [TierMode::Solo, TierMode::TwoTier, TierMode::ThreeTier];
            screen.draft.tier_mode = step_cycle(&modes, screen.draft.tier_mode, 1);
            screen.clamp_focus();
            TiersKeyOutcome::None
        }
        TiersRow::Delegation => {
            let policies = [DelegationPolicy::Flexible, DelegationPolicy::Coordinator];
            screen.draft.delegation_policy =
                step_cycle(&policies, screen.draft.delegation_policy, 1);
            TiersKeyOutcome::None
        }
        TiersRow::DelegationTimeout => {
            screen.draft.delegation_timeout_secs =
                step_delegation_timeout(screen.draft.delegation_timeout_secs, 1);
            TiersKeyOutcome::None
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
            TiersKeyOutcome::None
        }
        TiersRow::TierModel(tier) => {
            let harness_id = screen.draft.harness(tier).to_owned();
            if harness_id.is_empty() {
                return TiersKeyOutcome::None;
            }
            let picker = build_tier_model_picker(screen, tier, &harness_id);
            TiersKeyOutcome::Picker(picker)
        }
        TiersRow::TierEffort(tier) => {
            step_row_value(screen, row, 1, &[]);
            TiersKeyOutcome::None
        }
        TiersRow::DefaultModel(index) => {
            let Some((id, harness)) = screen.configured.get(index) else {
                return TiersKeyOutcome::None;
            };
            let picker = build_default_model_picker(screen, index, id, harness);
            TiersKeyOutcome::Picker(picker)
        }
        TiersRow::DefaultEffort(index) => {
            step_row_value(screen, TiersRow::DefaultEffort(index), 1, &[]);
            TiersKeyOutcome::None
        }
        TiersRow::ProbeModels(index) => {
            let Some((id, harness)) = screen.configured.get(index) else {
                return TiersKeyOutcome::None;
            };
            TiersKeyOutcome::Action(UiAction::ProbeHarness {
                label: id.clone(),
                harness_id: Some(id.clone()),
                harness: harness.clone(),
                in_form: false,
            })
        }
        TiersRow::Save => {
            TiersKeyOutcome::Action(UiAction::ApplyFusion(build_fusion_apply(screen, false)))
        }
        TiersRow::SaveApply => {
            let _ = has_live;
            TiersKeyOutcome::Action(UiAction::ApplyFusion(build_fusion_apply(screen, true)))
        }
    }
}

pub(crate) fn build_tier_model_picker(
    screen: &TiersScreen,
    tier: Tier,
    harness_id: &str,
) -> ModelPickerState {
    let mut models = screen
        .harness_models
        .get(harness_id)
        .cloned()
        .unwrap_or_default();
    let inherit_label = match screen
        .draft
        .defaults
        .get(harness_id)
        .map(|default| default.model.as_str())
    {
        Some(model) if !model.is_empty() => {
            t!(tiers::INHERIT_HARNESS_DEFAULT_MODEL, model = model).into_owned()
        }
        _ => t!(tiers::INHERIT_HARNESS_DEFAULT).into_owned(),
    };
    models.insert(
        0,
        acpc_protocol::capabilities::SessionModel {
            id: String::new(),
            name: inherit_label,
            description: None,
        },
    );
    let fallback_effort_options = screen
        .harness_effort_options
        .get(harness_id)
        .cloned()
        .unwrap_or_default();
    let model_effort_options = screen
        .harness_model_effort_options
        .get(harness_id)
        .cloned()
        .unwrap_or_default();
    let mut model_efforts = screen
        .harness_model_efforts
        .get(harness_id)
        .cloned()
        .unwrap_or_default();
    let current = screen.draft.model(tier);
    let model = non_empty(current).unwrap_or_else(|| DEFAULT_MODEL_EFFORT_KEY.to_owned());
    if let Some(effort) = non_empty(screen.draft.effort(tier)) {
        model_efforts.insert(model, effort);
    } else if let Some(effort) = screen.harness_current_effort.get(harness_id).cloned() {
        let has_saved_effort = model_efforts.contains_key(&model)
            || model_efforts.contains_key(DEFAULT_MODEL_EFFORT_KEY);
        if !has_saved_effort {
            model_efforts.insert(model, effort);
        }
    }
    let mut picker = ModelPickerState {
        title: t!(
            tiers::PICKER_TITLE_TIER,
            tier = tier.label(),
            harness = harness_id
        )
        .into_owned(),
        harness_id: harness_id.to_owned(),
        models,
        current_model: non_empty(current),
        effort_options: fallback_effort_options.clone(),
        fallback_effort_options,
        model_effort_options,
        model_efforts,
        probing_model: None,
        effort_selected: 0,
        loading: false,
        query: TextInput::default(),
        selected: 0,
        scroll: 0,
        target: ModelPickerTarget::TierModel(tier),
        return_overlay: None,
    };
    picker.sync_effort_to_highlighted();
    picker.loading = screen.catalog_stale(harness_id) || !picker.highlighted_model_probed();
    picker
}

pub(crate) fn build_default_model_picker(
    screen: &TiersScreen,
    index: usize,
    harness_id: &str,
    harness: &acpc_core::Harness,
) -> ModelPickerState {
    let mut models = screen
        .harness_models
        .get(harness_id)
        .cloned()
        .unwrap_or_default();
    models.insert(
        0,
        acpc_protocol::capabilities::SessionModel {
            id: String::new(),
            name: t!(tiers::AGENT_DEFAULT).into_owned(),
            description: None,
        },
    );
    let fallback_effort_options = screen
        .harness_effort_options
        .get(harness_id)
        .cloned()
        .unwrap_or_default();
    let model_effort_options = screen
        .harness_model_effort_options
        .get(harness_id)
        .cloned()
        .unwrap_or_default();
    let mut model_efforts = screen
        .harness_model_efforts
        .get(harness_id)
        .cloned()
        .unwrap_or_default();
    let draft_default = screen.draft.defaults.get(harness_id);
    if let Some(default) = draft_default
        && let Some(effort) = non_empty(&default.effort)
    {
        let model =
            non_empty(&default.model).unwrap_or_else(|| DEFAULT_MODEL_EFFORT_KEY.to_owned());
        model_efforts.insert(model, effort);
    }
    let mut picker = ModelPickerState {
        title: t!(tiers::PICKER_TITLE_DEFAULT, harness = harness_id).into_owned(),
        harness_id: harness_id.to_owned(),
        models,
        current_model: harness.default_model.clone(),
        effort_options: fallback_effort_options.clone(),
        fallback_effort_options,
        model_effort_options,
        model_efforts,
        probing_model: None,
        effort_selected: 0,
        loading: false,
        query: TextInput::default(),
        selected: 0,
        scroll: 0,
        target: ModelPickerTarget::HarnessDefault {
            harness_id_index: index,
        },
        return_overlay: None,
    };
    picker.sync_effort_to_highlighted();
    picker.loading = screen.catalog_stale(harness_id) || !picker.highlighted_model_probed();
    picker
}
