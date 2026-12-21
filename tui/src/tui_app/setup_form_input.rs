use acpc_core::{DelegationPolicy, TierMode};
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
        KeyCode::Down | KeyCode::Tab => {
            form.focused = (form.focused + 1) % count;
            return UiAction::None;
        }
        KeyCode::Up | KeyCode::BackTab => {
            form.focused = (form.focused + count - 1) % count;
            return UiAction::None;
        }
        KeyCode::Enter => match slot {
            HarnessFormSlot::ToggleAdvanced => {
                form.show_advanced = !form.show_advanced;
                form.focused = form.focused.min(form.focus_slots().len().saturating_sub(1));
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
        KeyCode::Char(' ') | KeyCode::Left | KeyCode::Right
            if slot == HarnessFormSlot::ToggleAdvanced =>
        {
            form.show_advanced = !form.show_advanced;
            form.focused = form.focused.min(form.focus_slots().len().saturating_sub(1));
            return UiAction::None;
        }
        KeyCode::Char(' ') | KeyCode::Left | KeyCode::Right
            if slot == HarnessFormSlot::ConsumerSub =>
        {
            form.consumer_subscription = !form.consumer_subscription;
            return UiAction::None;
        }
        KeyCode::Left | KeyCode::Right
            if matches!(
                slot,
                HarnessFormSlot::Probe | HarnessFormSlot::Save | HarnessFormSlot::Cancel
            ) =>
        {
            let first_action = count.saturating_sub(3);
            let offset = form.focused.saturating_sub(first_action);
            let delta = if key.code == KeyCode::Left { 2 } else { 1 };
            form.focused = first_action + (offset + delta) % 3;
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
    let current_model = non_empty(form.default_model.value());
    let fallback_effort_options = form.probed_effort_options.clone();
    let mut model_effort_options = std::collections::BTreeMap::new();
    if let Some(model_id) = form.probed_effort_model.as_ref() {
        model_effort_options.insert(model_id.clone(), form.probed_effort_options.clone());
    }
    let mut model_efforts = std::collections::BTreeMap::new();
    if let (Some(model_id), Some(effort)) = (current_model.clone(), form.default_effort.clone()) {
        model_efforts.insert(model_id, effort);
    } else if let (Some(model_id), Some(effort)) = (
        form.probed_effort_model.clone(),
        form.probed_current_effort.clone(),
    ) {
        model_efforts.insert(model_id, effort);
    }
    let mut picker = ModelPickerState {
        title: format!("Pick Default Model for '{id}'"),
        harness_id: id,
        models: form.probed_models.clone(),
        current_model,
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
        allow_save_default: false,
        target: ModelPickerTarget::FormDefaultModel,
        return_to_setup: Some(Box::new(setup.clone())),
    };
    picker.sync_effort_to_highlighted();
    Some(picker)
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
            let auto_detect = harness.args.is_empty() && form.probed_models.is_empty();
            UiAction::SaveHarness {
                original_id: form.original_id.clone(),
                id,
                harness,
                discovered_models: form.probed_models.clone(),
                discovered_effort_model: form.probed_effort_model.clone(),
                discovered_effort_options: form.probed_effort_options.clone(),
                default_effort: form.default_effort.clone(),
                auto_detect,
            }
        }
        Err(message) => {
            form.error = message;
            UiAction::None
        }
    }
}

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
        KeyCode::Up | KeyCode::Char('k') => {
            setup.model_selected = setup.model_selected.saturating_sub(1);
            if setup.model_selected < setup.model_scroll {
                setup.model_scroll = setup.model_selected;
            }
            UiAction::None
        }
        KeyCode::Down | KeyCode::Char('j') => {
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
