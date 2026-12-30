pub(crate) use super::tiers_picker_build::{build_default_model_picker, build_tier_model_picker};
use acpc_core::{DEFAULT_MODEL_EFFORT_KEY, DelegationPolicy, HarnessDefaults, TierMode};
use acpc_protocol::capabilities::SessionConfigChoice;
use crossterm::event::{KeyCode, KeyEvent};

use crate::tui_app::background::PendingOpKind;
use crate::tui_app::connect_state::ConnectPane;
use crate::tui_app::input::{FusionApply, UiAction, delete_confirmation_answer};
use crate::tui_app::overlay_state::{ModelPickerState, Overlay, SetupOverlay, SetupTab, non_empty};
use crate::tui_app::state::TuiState;
use crate::tui_app::tiers_state::{
    CandidateSlot, HarnessDropdown, TiersRow, TiersScreen, step_cycle, step_delegation_timeout,
};

fn build_fusion_apply(screen: &TiersScreen, apply_to_session: bool) -> FusionApply {
    let draft = screen.draft_to_save();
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
            Some(HarnessDefaults {
                harness_id: id.clone(),
                model_id: non_empty(&draft_default.model),
                effort: non_empty(&draft_default.effort),
            })
        })
        .collect();
    FusionApply {
        setup: draft.setup(),
        opened_setup: screen
            .saved_draft
            .as_ref()
            .map(super::tiers_state::TiersDraft::setup),
        harness_defaults,
        apply_to_session,
    }
}

pub(crate) fn apply_closed_tiers(state: &mut TuiState, screen: Box<TiersScreen>) -> UiAction {
    if !screen.has_edits_to_apply() {
        return UiAction::None;
    }
    let is_open = state.session.session_connected && !state.session_is_starting();
    let apply = build_fusion_apply(&screen, is_open);
    state.overlay.closed_tiers = Some(screen);
    UiAction::ApplyFusion(apply)
}

pub(crate) fn switch_setup_tab(state: &mut TuiState, target: SetupTab) -> UiAction {
    let Some(Overlay::Setup(mut setup)) = state.overlay.overlay.take() else {
        return UiAction::None;
    };
    if setup.active_tab == target || !setup.can_switch_tabs() || state.pending_op_saves_harness() {
        state.overlay.overlay = Some(Overlay::Setup(setup));
        return UiAction::None;
    }
    let action = match (setup.active_tab, target) {
        (SetupTab::Tiers, SetupTab::Harnesses) => {
            setup.tiers.clear_inactive_note_edit();
            if setup.tiers.has_edits_to_apply() {
                let is_open = state.session.session_connected && !state.session_is_starting();
                let apply = build_fusion_apply(&setup.tiers, is_open);
                UiAction::ApplyFusion(apply)
            } else {
                UiAction::None
            }
        }
        (SetupTab::Harnesses, SetupTab::Tiers) => {
            if setup.connect.configured.is_empty() {
                setup.tiers.focused = TiersRow::Mode;
            }
            UiAction::None
        }
        _ => UiAction::None,
    };
    setup.active_tab = target;
    if target == SetupTab::Harnesses && setup.connect.configured.is_empty() {
        setup.connect.active_pane = ConnectPane::Configured;
        setup.connect.left_selected = 0;
    }
    state.overlay.overlay = Some(Overlay::Setup(setup));
    action
}

pub(crate) fn handle_tiers_key(state: &mut TuiState, key: KeyEvent) -> UiAction {
    let Some(Overlay::Setup(mut setup)) = state.overlay.overlay.take() else {
        return UiAction::None;
    };
    if key.code == KeyCode::Esc {
        let belongs_to_tiers = |op: &PendingOpKind| {
            matches!(
                op,
                PendingOpKind::ProbingHarness(_) | PendingOpKind::ApplyingFusion
            )
        };
        if !setup.tiers.loading && state.cancel_pending_op_if(belongs_to_tiers) {
            state.overlay.overlay = Some(Overlay::Setup(setup));
            return UiAction::None;
        }
        if setup.tiers.pending_remove.take().is_some() {
            setup.tiers.status.clear();
            state.overlay.overlay = Some(Overlay::Setup(setup));
            return UiAction::None;
        }
        if setup.tiers.dropdown.take().is_some() || setup.tiers.undo_note_edit() {
            state.overlay.overlay = Some(Overlay::Setup(setup));
            return UiAction::None;
        }
        return apply_closed_tiers(state, Box::new(setup.tiers));
    }

    if let Some(slot) = setup.tiers.pending_remove {
        if let Some(confirmed) = delete_confirmation_answer(key.code) {
            setup.tiers.pending_remove = None;
            setup.tiers.status.clear();
            if confirmed {
                setup.tiers.remove_candidate(slot);
            }
        }
        state.overlay.overlay = Some(Overlay::Setup(setup));
        return UiAction::None;
    }

    if let Some(dropdown) = setup.tiers.dropdown {
        handle_dropdown_key(&mut setup.tiers, dropdown, key.code);
        state.overlay.overlay = Some(Overlay::Setup(setup));
        return UiAction::None;
    }

    if setup.tiers.edits_note() {
        setup.tiers.handle_note_key(key);
        state.overlay.overlay = Some(Overlay::Setup(setup));
        return UiAction::None;
    }

    if setup.tiers.configured.is_empty() {
        if matches!(key.code, KeyCode::Enter | KeyCode::Char(' ')) && !setup.tiers.loading {
            state.overlay.overlay = Some(Overlay::Setup(setup));
            return switch_setup_tab(state, SetupTab::Harnesses);
        }
        state.overlay.overlay = Some(Overlay::Setup(setup));
        return UiAction::None;
    }

    let focused = setup.tiers.focused;
    match key.code {
        KeyCode::Up => setup.tiers.move_focus(-1),
        KeyCode::Down => setup.tiers.move_focus(1),
        KeyCode::PageUp => setup.tiers.move_focus(-8),
        KeyCode::PageDown => setup.tiers.move_focus(8),
        KeyCode::Home => setup.tiers.move_focus(isize::MIN),
        KeyCode::End => setup.tiers.move_focus(isize::MAX),
        KeyCode::Left => {
            step_row_value(&mut setup.tiers, focused, -1);
        }
        KeyCode::Right => {
            step_row_value(&mut setup.tiers, focused, 1);
        }
        KeyCode::Delete | KeyCode::Backspace => {
            if !setup.tiers.reset_model_to_default(focused)
                && key.code == KeyCode::Delete
                && let Some(slot) = setup.tiers.removable_candidate_slot(focused)
            {
                setup.tiers.request_remove_candidate(slot);
            }
        }
        KeyCode::Char('d') => {
            if let Some(slot) = setup.tiers.removable_candidate_slot(focused) {
                setup.tiers.request_remove_candidate(slot);
            }
        }
        KeyCode::Enter | KeyCode::Char(' ') => {
            return activate_tiers_row(state, setup, focused);
        }
        _ => {}
    }
    state.overlay.overlay = Some(Overlay::Setup(setup));
    UiAction::None
}

pub(crate) fn activate_tiers_row(
    state: &mut TuiState,
    mut setup: Box<SetupOverlay>,
    row: TiersRow,
) -> UiAction {
    match activate_row(&mut setup.tiers, row) {
        TiersRowOutcome::None => {
            state.overlay.overlay = Some(Overlay::Setup(setup));
            UiAction::None
        }
        TiersRowOutcome::Action(action) => {
            state.overlay.overlay = Some(Overlay::Setup(setup));
            *action
        }
        TiersRowOutcome::Picker(picker) => open_tiers_model_picker(state, setup, picker),
    }
}

fn open_tiers_model_picker(
    state: &mut TuiState,
    setup: Box<SetupOverlay>,
    mut picker: Box<ModelPickerState>,
) -> UiAction {
    let action = if picker.loading {
        let model_id = picker.highlighted_model_id();
        picker.probing_model.clone_from(&model_id);
        UiAction::ProbeActiveHarnessForPicker {
            harness_id: picker.harness_id.clone(),
            model_id,
        }
    } else {
        UiAction::None
    };
    picker.return_overlay = Some(Box::new(Overlay::Setup(setup)));
    state.overlay.overlay = Some(Overlay::ModelPicker(picker));
    action
}

enum TiersRowOutcome {
    None,
    Action(Box<UiAction>),
    Picker(Box<ModelPickerState>),
}

fn handle_dropdown_key(screen: &mut TiersScreen, dropdown: HarnessDropdown, key: KeyCode) {
    match key {
        KeyCode::Up => screen.move_dropdown(-1),
        KeyCode::Down => screen.move_dropdown(1),
        KeyCode::PageUp => screen.move_dropdown(-8),
        KeyCode::PageDown => screen.move_dropdown(8),
        KeyCode::Home => screen.move_dropdown(isize::MIN),
        KeyCode::End => screen.move_dropdown(isize::MAX),
        KeyCode::Enter | KeyCode::Char(' ') => screen.pick_dropdown_option(dropdown.selected),
        _ => {}
    }
}

fn step_candidate_harness(screen: &mut TiersScreen, slot: CandidateSlot, delta: isize) {
    let names: Vec<String> = screen.configured.iter().map(|(id, _)| id.clone()).collect();
    if names.is_empty() {
        return;
    }
    let current = screen.draft.harness(slot).to_owned();
    let next = step_cycle(
        &names.iter().map(String::as_str).collect::<Vec<_>>(),
        current.as_str(),
        delta,
    );
    screen.set_candidate_harness(slot, next);
}

fn step_effort(options: &[SessionConfigChoice], current: &str, delta: isize) -> Option<String> {
    let values: Vec<&str> = std::iter::once("")
        .chain(options.iter().map(|choice| choice.value.as_str()))
        .collect();
    non_empty(step_cycle(&values, current, delta))
}

pub(crate) fn step_row_value(screen: &mut TiersScreen, row: TiersRow, delta: isize) {
    match row {
        TiersRow::Mode => {
            let modes = [TierMode::Solo, TierMode::TwoTier, TierMode::ThreeTier];
            screen.draft.tier_mode = step_cycle(&modes, screen.draft.tier_mode, delta);
            screen.fill_active_tiers();
            screen.keep_focus_valid();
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
        TiersRow::TierHarness(slot) => step_candidate_harness(screen, slot, delta),
        TiersRow::TierEffort(slot) => {
            let options = screen.effort_options_for_candidate(slot);
            if let Some(candidate) = screen.draft.candidate_mut(slot)
                && !options.is_empty()
            {
                let current = candidate.effort.clone().unwrap_or_default();
                candidate.effort = step_effort(&options, &current, delta);
            }
        }
        TiersRow::Candidate(slot) => {
            screen.draft.step_intelligence(slot, delta);
        }
        TiersRow::CandidateLimit(slot) => {
            if let Some(candidate) = screen.draft.candidate(slot).cloned() {
                let model = candidate.model_id.as_deref();
                screen.draft.step_limit(&candidate.harness_id, model, delta);
            }
        }
        TiersRow::DefaultEffort(index) => {
            let options = screen.effort_options_for_default(index);
            if let Some((id, _)) = screen.configured.get(index)
                && let Some(default) = screen.draft.defaults.get_mut(id)
                && !options.is_empty()
            {
                default.effort = step_effort(&options, &default.effort, delta).unwrap_or_default();
            }
        }
        TiersRow::HarnessLimit(index) => {
            if let Some((id, _)) = screen.configured.get(index) {
                screen.draft.step_limit(id, None, delta);
            }
        }
        TiersRow::OtherLimit(index) => {
            if let Some(limit) = screen.draft.concurrency_limits.get(index).cloned() {
                let model = limit.model_id.as_deref();
                screen.draft.step_limit(&limit.harness_id, model, delta);
            }
        }
        TiersRow::TierModel(_)
        | TiersRow::Note(_)
        | TiersRow::RemoveCandidate(_)
        | TiersRow::AddCandidate(_)
        | TiersRow::HarnessDefaults(_)
        | TiersRow::DefaultModel(_)
        | TiersRow::ProbeModels(_) => {}
    }
}

fn activate_row(screen: &mut TiersScreen, row: TiersRow) -> TiersRowOutcome {
    match row {
        TiersRow::Mode
        | TiersRow::Delegation
        | TiersRow::DelegationTimeout
        | TiersRow::TierEffort(_)
        | TiersRow::CandidateLimit(_)
        | TiersRow::DefaultEffort(_)
        | TiersRow::HarnessLimit(_)
        | TiersRow::OtherLimit(_) => step_row_value(screen, row, 1),
        TiersRow::Candidate(_) | TiersRow::HarnessDefaults(_) => screen.toggle_opened(row),
        TiersRow::RemoveCandidate(slot) => screen.request_remove_candidate(slot),
        TiersRow::Note(slot) => screen.edit_note(slot),
        TiersRow::AddCandidate(tier) => screen.add_candidate(tier),
        TiersRow::TierHarness(slot) => open_harness_dropdown(screen, slot),
        TiersRow::TierModel(slot) => {
            let harness_id = screen.draft.harness(slot).to_owned();
            if !harness_id.is_empty() {
                let picker = build_tier_model_picker(screen, slot, &harness_id);
                return TiersRowOutcome::Picker(Box::new(picker));
            }
        }
        TiersRow::DefaultModel(index) => {
            if let Some((id, harness)) = screen.configured.get(index) {
                let picker = build_default_model_picker(screen, index, id, harness);
                return TiersRowOutcome::Picker(Box::new(picker));
            }
        }
        TiersRow::ProbeModels(index) => {
            if let Some((id, harness)) = screen.configured.get(index) {
                return TiersRowOutcome::Action(Box::new(UiAction::ProbeHarness {
                    label: id.clone(),
                    harness_id: Some(id.clone()),
                    harness: harness.clone(),
                    in_form: false,
                }));
            }
        }
    }
    TiersRowOutcome::None
}

fn open_harness_dropdown(screen: &mut TiersScreen, slot: CandidateSlot) {
    let current = screen.draft.harness(slot);
    let selected = screen
        .configured
        .iter()
        .position(|(id, _)| id == current)
        .unwrap_or(0);
    screen.dropdown = Some(HarnessDropdown { slot, selected });
}
