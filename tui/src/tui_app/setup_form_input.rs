use acpc_core::{FusionProfile, TierMode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::{
    HarnessForm, HarnessFormSlot, ModelPickerState, ModelPickerTarget, SetupScreen, TierRow,
    non_empty,
};
use crate::tui_app::setup_input::{build_fusion_apply, open_model_picker_for_setup_row};
use crate::tui_app::text_input::TextInput;

pub fn handle_form_key(setup: &mut SetupScreen, key: KeyEvent) -> UiAction {
    let Some(form) = setup.form.as_mut() else {
        return UiAction::None;
    };
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('t') {
        return trigger_form_probe(form);
    }
    let slots = form.focus_slots();
    let count = slots.len();
    let slot = form.focused_slot();

    match key.code {
        KeyCode::Tab | KeyCode::Down => {
            form.focused = (form.focused + 1) % count;
            return UiAction::None;
        }
        KeyCode::BackTab | KeyCode::Up => {
            form.focused = (form.focused + count - 1) % count;
            return UiAction::None;
        }
        KeyCode::Enter => match slot {
            HarnessFormSlot::ToggleAdvanced => {
                form.show_advanced = !form.show_advanced;
                return UiAction::None;
            }
            HarnessFormSlot::DefaultModel if !form.probed_models.is_empty() => {
                return UiAction::OpenFormModelPicker;
            }
            HarnessFormSlot::ConsumerSub => {
                form.consumer_subscription = !form.consumer_subscription;
                return UiAction::None;
            }
            HarnessFormSlot::Probe => return trigger_form_probe(form),
            HarnessFormSlot::Save => return submit_form(form),
            HarnessFormSlot::Cancel => {
                setup.form = None;
                return UiAction::None;
            }
            _ => {
                form.focused = (form.focused + 1) % count;
                return UiAction::None;
            }
        },
        KeyCode::Char(' ') if slot == HarnessFormSlot::ToggleAdvanced => {
            form.show_advanced = !form.show_advanced;
            return UiAction::None;
        }
        KeyCode::Char(' ') | KeyCode::Left | KeyCode::Right
            if slot == HarnessFormSlot::ConsumerSub =>
        {
            form.consumer_subscription = !form.consumer_subscription;
            return UiAction::None;
        }
        _ => {}
    }

    match slot {
        HarnessFormSlot::CommandLine => {
            form.command_line.handle_key(key);
        }
        HarnessFormSlot::DefaultModel => {
            form.default_model.handle_key(key);
        }
        HarnessFormSlot::IdOverride => {
            if form.id_override.handle_key(key) {
                form.id_touched = !form.id_override.is_empty();
            }
        }
        HarnessFormSlot::Env => {
            form.env.handle_key(key);
        }
        HarnessFormSlot::Login => {
            form.login.handle_key(key);
        }
        _ => {}
    }
    UiAction::None
}

pub fn take_form_model_picker(
    setup: &mut SetupScreen,
    action: &UiAction,
) -> Option<ModelPickerState> {
    if !matches!(action, UiAction::OpenFormModelPicker) {
        return None;
    }
    let form = setup.form.as_ref()?;
    let id = form.derived_id();
    Some(ModelPickerState {
        title: format!("Pick Default Model for '{id}'"),
        harness_id: id,
        models: form.probed_models.clone(),
        current_model: non_empty(form.default_model.value()),
        query: TextInput::default(),
        selected: 0,
        scroll: 0,
        allow_save_default: false,
        target: ModelPickerTarget::FormDefaultModel,
        return_to_setup: Some(Box::new(setup.clone())),
    })
}

pub fn trigger_form_probe(form: &mut HarnessForm) -> UiAction {
    match form.to_harness() {
        Ok((id, harness)) => {
            form.error.clear();
            UiAction::ProbeHarness {
                label: id,
                harness_id: form.original_id.clone(),
                harness,
                in_form: true,
            }
        }
        Err(message) => {
            form.error = message;
            UiAction::None
        }
    }
}

pub fn submit_form(form: &mut HarnessForm) -> UiAction {
    match form.to_harness() {
        Ok((id, harness)) => {
            form.error.clear();
            UiAction::SaveHarness {
                original_id: form.original_id.clone(),
                id,
                harness,
                discovered_models: form.probed_models.clone(),
            }
        }
        Err(message) => {
            form.error = message;
            UiAction::None
        }
    }
}

pub fn handle_save_profile_input(setup: &mut SetupScreen, key: KeyEvent) -> UiAction {
    let Some(input) = setup.saving_profile.as_mut() else {
        return UiAction::None;
    };
    if key.code == KeyCode::Enter {
        let name = input.value().trim().to_owned();
        setup.saving_profile = None;
        if name.is_empty() {
            return UiAction::None;
        }
        return UiAction::SaveFusionProfile(FusionProfile {
            name,
            tier_mode: setup.tier_mode,
            lead_harness: setup.lead_harness.clone(),
            lead_model: non_empty(&setup.lead_model),
            middle_harness: (setup.tier_mode == TierMode::ThreeTier)
                .then(|| setup.middle_harness.clone()),
            middle_model: (setup.tier_mode == TierMode::ThreeTier)
                .then(|| non_empty(&setup.middle_model))
                .flatten(),
            worker_harness: (setup.tier_mode != TierMode::Solo)
                .then(|| setup.worker_harness.clone()),
            worker_model: (setup.tier_mode != TierMode::Solo)
                .then(|| non_empty(&setup.worker_model))
                .flatten(),
        });
    }
    input.handle_key(key);
    UiAction::None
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
        KeyCode::Up | KeyCode::Char('k') => {
            setup.model_selected = setup.model_selected.saturating_sub(1);
            UiAction::None
        }
        KeyCode::Down | KeyCode::Char('j') => {
            if setup.model_selected + 1 < total {
                setup.model_selected += 1;
            }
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
                };
            }
            let tier_offset = setup.model_selected.saturating_sub(setup.configured.len());
            match (setup.tier_mode, tier_offset) {
                (_, 0) => setup.lead_model.clear(),
                (TierMode::ThreeTier, 1) => setup.middle_model.clear(),
                (TierMode::ThreeTier, 2) | (TierMode::TwoTier, 1) => setup.worker_model.clear(),
                _ => {}
            }
            UiAction::ApplyFusion(build_fusion_apply(setup, true))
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
        TierRow::LeadHarness => cycle_str(names, &mut setup.lead_harness, delta),
        TierRow::MiddleHarness => cycle_str(names, &mut setup.middle_harness, delta),
        TierRow::WorkerHarness => cycle_str(names, &mut setup.worker_harness, delta),
        TierRow::AuthorizeWorkers => {
            setup.allow_automated_workers = !setup.allow_automated_workers;
            setup.status.clear();
        }
        TierRow::Profile if !setup.profiles.is_empty() => {
            let len = setup.profiles.len();
            setup.selected_profile = if delta >= 0 {
                (setup.selected_profile + 1) % len
            } else {
                (setup.selected_profile + len - 1) % len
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
