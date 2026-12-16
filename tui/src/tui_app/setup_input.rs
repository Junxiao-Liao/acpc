use std::collections::BTreeMap;

use acpc_core::{Harness, RegistryResolution, TierMode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::tui_app::input::{FusionApply, UiAction};
use crate::tui_app::overlay_state::{
    HarnessForm, HarnessPane, ModelPickerState, ModelPickerTarget, Overlay, RunnerConsent,
    SetupScreen, SetupStep, TierDropdown, TierRow, non_empty,
};
use crate::tui_app::setup_form_input::{
    handle_form_key, handle_models_step_key, step_tier_row, take_form_model_picker,
};
use crate::tui_app::state::TuiState;
use crate::tui_app::text_input::TextInput;

pub fn handle_setup_key(state: &mut TuiState, key: KeyEvent) -> UiAction {
    let Some(Overlay::Setup(mut setup)) = state.overlay.take() else {
        return UiAction::None;
    };

    if key.code == KeyCode::Esc {
        if setup.loading {
            return UiAction::None;
        }
        if state.cancel_pending_op() {
            state.overlay = Some(Overlay::Setup(setup));
            return UiAction::None;
        }
        if setup.tier_dropdown.take().is_some() {
            state.overlay = Some(Overlay::Setup(setup));
            return UiAction::None;
        }
        if setup.pending_consent.take().is_some() {
            state.overlay = Some(Overlay::Setup(setup));
            return UiAction::None;
        }
        if setup.pending_delete.take().is_some() {
            setup.status.clear();
            state.overlay = Some(Overlay::Setup(setup));
            return UiAction::None;
        }
        if setup.form.take().is_some() {
            state.overlay = Some(Overlay::Setup(setup));
            return UiAction::None;
        }
        if setup.filtering {
            setup.filtering = false;
            state.overlay = Some(Overlay::Setup(setup));
            return UiAction::None;
        }
        if !setup.filter.is_empty() && setup.step == SetupStep::Harnesses && setup.form.is_none() {
            setup.filter.clear();
            setup.right_selected = 0;
            setup.right_scroll = 0;
            state.overlay = Some(Overlay::Setup(setup));
            return UiAction::None;
        }
        if setup.first_run && setup.configured.is_empty() {
            state.overlay = Some(Overlay::Setup(setup));
            return UiAction::Quit;
        }
        return UiAction::None;
    }

    if setup.loading {
        state.overlay = Some(Overlay::Setup(setup));
        return UiAction::None;
    }

    if let Some(delete_id) = setup.pending_delete.clone() {
        let action = match key.code {
            KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => {
                setup.pending_delete = None;
                setup.status.clear();
                UiAction::DeleteHarness(delete_id)
            }
            KeyCode::Char('n') | KeyCode::Char('N') => {
                setup.pending_delete = None;
                setup.status.clear();
                UiAction::None
            }
            _ => UiAction::None,
        };
        state.overlay = Some(Overlay::Setup(setup));
        return action;
    }

    if let Some(consent) = setup.pending_consent.clone() {
        let action = match key.code {
            KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => {
                setup.pending_consent = None;
                UiAction::SaveHarness {
                    original_id: None,
                    id: consent.id,
                    harness: Harness {
                        command: consent.command,
                        args: consent.args,
                        env: BTreeMap::new(),
                        login: None,
                        consumer_subscription: false,
                        default_model: None,
                    },
                    discovered_models: Vec::new(),
                    auto_detect: false,
                }
            }
            KeyCode::Char('n') | KeyCode::Char('N') => {
                setup.pending_consent = None;
                UiAction::None
            }
            _ => UiAction::None,
        };
        state.overlay = Some(Overlay::Setup(setup));
        return action;
    }

    if setup.form.is_some() {
        let action = handle_form_key(&mut setup, key);
        if let Some(picker) = take_form_model_picker(&mut setup, &action) {
            state.overlay = Some(Overlay::ModelPicker(Box::new(picker)));
            return UiAction::None;
        }
        state.overlay = Some(Overlay::Setup(setup));
        return action;
    }

    if setup.filtering {
        match key.code {
            KeyCode::Enter | KeyCode::Char('/') => {
                setup.filtering = false;
                setup.active_pane = HarnessPane::Registry;
                setup.clamp_selections();
            }
            _ => {
                setup.filter.handle_key(key);
                setup.right_selected = 0;
                setup.right_scroll = 0;
            }
        }
        state.overlay = Some(Overlay::Setup(setup));
        return UiAction::None;
    }

    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('n') {
        if setup.configured.is_empty() {
            state.overlay = Some(Overlay::Setup(setup));
            return UiAction::None;
        }
        return start_session_from_setup(&setup);
    }

    match key.code {
        KeyCode::Char(ch @ '1'..='3') => {
            setup.tier_dropdown = None;
            setup.step = SetupStep::from_index((ch as usize) - ('1' as usize));
            state.overlay = Some(Overlay::Setup(setup));
            return UiAction::None;
        }
        KeyCode::Tab => {
            setup.tier_dropdown = None;
            setup.step = SetupStep::from_index((setup.step.index() + 1) % 3);
            state.overlay = Some(Overlay::Setup(setup));
            return UiAction::None;
        }
        KeyCode::BackTab => {
            setup.tier_dropdown = None;
            setup.step = SetupStep::from_index((setup.step.index() + 2) % 3);
            state.overlay = Some(Overlay::Setup(setup));
            return UiAction::None;
        }
        _ => {}
    }

    let mut open_picker: Option<ModelPickerState> = None;
    let action = match setup.step {
        SetupStep::Harnesses => handle_harnesses_step_key(&mut setup, key, &mut open_picker),
        SetupStep::Tiers => handle_tiers_step_key(&mut setup, key),
        SetupStep::Models => handle_models_step_key(&mut setup, key, &mut open_picker),
    };

    if let Some(mut picker) = open_picker {
        picker.return_to_setup = Some(setup);
        state.overlay = Some(Overlay::ModelPicker(Box::new(picker)));
        return UiAction::None;
    }
    state.overlay = Some(Overlay::Setup(setup));
    action
}

pub fn start_session_from_setup(setup: &SetupScreen) -> UiAction {
    UiAction::ApplyFusion(build_fusion_apply(setup, true))
}

pub fn build_fusion_apply(setup: &SetupScreen, save_default: bool) -> FusionApply {
    FusionApply {
        tier_mode: setup.tier_mode,
        lead_harness: setup.lead_harness.clone(),
        lead_model: non_empty(&setup.lead_model),
        middle_harness: (setup.tier_mode == TierMode::ThreeTier)
            .then(|| setup.middle_harness.clone()),
        middle_model: (setup.tier_mode == TierMode::ThreeTier)
            .then(|| non_empty(&setup.middle_model))
            .flatten(),
        worker_harness: (setup.tier_mode != TierMode::Solo).then(|| setup.worker_harness.clone()),
        worker_model: (setup.tier_mode != TierMode::Solo)
            .then(|| non_empty(&setup.worker_model))
            .flatten(),
        layering_policy: setup.layering_policy,
        allow_automated_workers: setup.tier_mode != TierMode::Solo,
        save_default,
    }
}

pub fn activate_registry_row(setup: &mut SetupScreen, index: usize) -> UiAction {
    let reg_list: Vec<_> = setup.filtered_registry().into_iter().cloned().collect();
    let Some(agent) = reg_list.get(index) else {
        return UiAction::None;
    };
    match &agent.resolution {
        RegistryResolution::LocalBinary { command, args } => {
            setup.pending_consent = Some(Box::new(RunnerConsent {
                id: agent.id.clone(),
                name: agent.name.clone(),
                runner: "local binary".to_owned(),
                package: String::new(),
                command: command.clone(),
                args: args.clone(),
                runner_available: true,
            }));
            UiAction::None
        }
        RegistryResolution::PackageRunner {
            runner,
            package,
            command,
            args,
            runner_available,
        } => {
            setup.pending_consent = Some(Box::new(RunnerConsent {
                id: agent.id.clone(),
                name: agent.name.clone(),
                runner: runner.clone(),
                package: package.clone(),
                command: command.clone(),
                args: args.clone(),
                runner_available: *runner_available,
            }));
            UiAction::None
        }
        RegistryResolution::Unavailable { .. } => {
            setup.form = Some(Box::new(HarnessForm::prefill_from_registry(agent)));
            UiAction::None
        }
    }
}

pub fn open_model_picker_for_setup_row(
    setup: &SetupScreen,
    row_index: usize,
) -> Option<ModelPickerState> {
    if row_index < setup.configured.len() {
        let (id, harness) = &setup.configured[row_index];
        let models = setup.harness_models.get(id).cloned().unwrap_or_default();
        return Some(ModelPickerState {
            title: format!("Default Model for '{id}'"),
            harness_id: id.clone(),
            models,
            current_model: harness.default_model.clone(),
            effort_options: Vec::new(),
            effort_selected: 0,
            loading: false,
            query: TextInput::default(),
            selected: 0,
            scroll: 0,
            allow_save_default: false,
            target: ModelPickerTarget::HarnessDefault {
                harness_id_index: row_index,
            },
            return_to_setup: None,
        });
    }
    let tier_offset = row_index - setup.configured.len();
    let mut slots: Vec<(ModelPickerTarget, &str, &str, &str)> = vec![(
        ModelPickerTarget::SetupTierLead,
        "Lead Tier Model",
        &setup.lead_harness,
        &setup.lead_model,
    )];
    if setup.tier_mode == TierMode::ThreeTier {
        slots.push((
            ModelPickerTarget::SetupTierMiddle,
            "Middle Tier Model",
            &setup.middle_harness,
            &setup.middle_model,
        ));
    }
    if setup.tier_mode != TierMode::Solo {
        slots.push((
            ModelPickerTarget::SetupTierWorker,
            "Worker Tier Model",
            &setup.worker_harness,
            &setup.worker_model,
        ));
    }
    let (target, label, harness_id, current) = slots.get(tier_offset)?;
    let models = setup
        .harness_models
        .get(*harness_id)
        .cloned()
        .unwrap_or_default();
    Some(ModelPickerState {
        title: format!("{label} ({harness_id})"),
        harness_id: (*harness_id).to_owned(),
        models,
        current_model: non_empty(current),
        effort_options: Vec::new(),
        effort_selected: 0,
        loading: false,
        query: TextInput::default(),
        selected: 0,
        scroll: 0,
        allow_save_default: false,
        target: *target,
        return_to_setup: None,
    })
}

fn handle_harnesses_step_key(
    setup: &mut SetupScreen,
    key: KeyEvent,
    open_picker: &mut Option<ModelPickerState>,
) -> UiAction {
    match key.code {
        KeyCode::Left => {
            setup.active_pane = HarnessPane::Configured;
            UiAction::None
        }
        KeyCode::Right => {
            setup.active_pane = HarnessPane::Registry;
            UiAction::None
        }
        KeyCode::Char('/') => {
            setup.active_pane = HarnessPane::Registry;
            setup.filtering = true;
            UiAction::None
        }
        KeyCode::Char('n') => {
            setup.form = Some(Box::new(HarnessForm::empty()));
            UiAction::None
        }
        KeyCode::Char('s') => UiAction::SyncRegistry,
        KeyCode::Up | KeyCode::Char('k') => {
            match setup.active_pane {
                HarnessPane::Configured => {
                    setup.left_selected = setup.left_selected.saturating_sub(1);
                    if setup.left_selected < setup.left_scroll {
                        setup.left_scroll = setup.left_selected;
                    }
                }
                HarnessPane::Registry => {
                    setup.right_selected = setup.right_selected.saturating_sub(1);
                    if setup.right_selected < setup.right_scroll {
                        setup.right_scroll = setup.right_selected;
                    }
                }
            }
            UiAction::None
        }
        KeyCode::Down | KeyCode::Char('j') => {
            move_harness_selection(setup, 1);
            UiAction::None
        }
        KeyCode::PageDown => {
            move_harness_selection(setup, 8);
            UiAction::None
        }
        KeyCode::PageUp => {
            move_harness_selection(setup, -8);
            UiAction::None
        }
        KeyCode::Home => {
            move_harness_selection(setup, isize::MIN / 2);
            UiAction::None
        }
        KeyCode::End => {
            move_harness_selection(setup, isize::MAX / 2);
            UiAction::None
        }
        KeyCode::Char('e') => {
            if setup.active_pane == HarnessPane::Configured
                && setup.left_selected >= 2
                && let Some((id, harness)) = setup.configured.get(setup.left_selected - 2)
            {
                let models = setup.harness_models.get(id).cloned().unwrap_or_default();
                setup.form = Some(Box::new(HarnessForm::from_existing(id, harness, models)));
            }
            UiAction::None
        }
        KeyCode::Char('m') => {
            if setup.active_pane == HarnessPane::Configured && setup.left_selected >= 2 {
                let idx = setup.left_selected - 2;
                *open_picker = open_model_picker_for_setup_row(setup, idx);
            }
            UiAction::None
        }
        KeyCode::Char('t') | KeyCode::Char('p') => {
            if setup.active_pane == HarnessPane::Configured
                && setup.left_selected >= 2
                && let Some((id, harness)) = setup.configured.get(setup.left_selected - 2)
            {
                return UiAction::ProbeHarness {
                    label: id.clone(),
                    harness_id: Some(id.clone()),
                    harness: harness.clone(),
                    in_form: false,
                };
            }
            UiAction::None
        }
        KeyCode::Char('d') | KeyCode::Delete => {
            if setup.active_pane == HarnessPane::Configured
                && setup.left_selected >= 2
                && let Some((id, _)) = setup.configured.get(setup.left_selected - 2)
            {
                setup.pending_delete = Some(id.clone());
                setup.status =
                    format!("Delete '{id}'? Press y/Enter to confirm or n/Esc to cancel.");
                setup.status_is_error = true;
            }
            UiAction::None
        }
        KeyCode::Enter => match setup.active_pane {
            HarnessPane::Configured => {
                if setup.left_selected == 0 {
                    setup.form = Some(Box::new(HarnessForm::empty()));
                    UiAction::None
                } else if setup.left_selected == 1 {
                    UiAction::SyncRegistry
                } else if let Some((id, _)) = setup.configured.get(setup.left_selected - 2) {
                    setup.lead_harness = id.clone();
                    setup.status = format!("Selected '{id}' as lead harness.");
                    setup.status_is_error = false;
                    UiAction::SelectDefaultHarness(id.clone())
                } else {
                    UiAction::None
                }
            }
            HarnessPane::Registry => activate_registry_row(setup, setup.right_selected),
        },
        _ => UiAction::None,
    }
}

fn move_harness_selection(setup: &mut SetupScreen, delta: isize) {
    match setup.active_pane {
        HarnessPane::Configured => {
            let max = (2 + setup.configured.len()).saturating_sub(1);
            setup.left_selected = if delta < 0 {
                setup.left_selected.saturating_sub(delta.unsigned_abs())
            } else {
                setup.left_selected.saturating_add(delta as usize).min(max)
            };
            if setup.left_selected < setup.left_scroll {
                setup.left_scroll = setup.left_selected;
            }
            let visible = 8;
            if setup.left_selected >= setup.left_scroll + visible {
                setup.left_scroll = setup.left_selected + 1 - visible;
            }
        }
        HarnessPane::Registry => {
            let max = setup.filtered_registry().len().saturating_sub(1);
            setup.right_selected = if delta < 0 {
                setup.right_selected.saturating_sub(delta.unsigned_abs())
            } else {
                setup.right_selected.saturating_add(delta as usize).min(max)
            };
            if setup.right_selected < setup.right_scroll {
                setup.right_scroll = setup.right_selected;
            }
            let visible = 8;
            if setup.right_selected >= setup.right_scroll + visible {
                setup.right_scroll = setup.right_selected + 1 - visible;
            }
        }
    }
}

fn handle_tiers_step_key(setup: &mut SetupScreen, key: KeyEvent) -> UiAction {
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
            TierRow::LayeringPolicy => {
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

pub fn open_tier_dropdown(setup: &mut SetupScreen, row: TierRow) {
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
