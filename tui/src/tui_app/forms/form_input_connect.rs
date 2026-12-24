use acpc_core::DEFAULT_MODEL_EFFORT_KEY;
use crossterm::event::{KeyCode, KeyEvent};

use rust_i18n::t;

use crate::strings::connect;
use crate::tui_app::connect_state::ConnectScreen;
use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::{HarnessForm, HarnessFormSlot};

pub(crate) fn handle_connect_form_key(connect: &mut ConnectScreen, key: KeyEvent) -> UiAction {
    let Some(form) = connect.form.as_mut() else {
        return UiAction::None;
    };
    let slots = form.focus_slots();
    let count = slots.len();
    let slot = form.focused_slot();

    match key.code {
        KeyCode::Down => {
            form.focused = (form.focused + 1) % count;
            return UiAction::None;
        }
        KeyCode::Up => {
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
                connect.form = None;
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

pub(crate) fn trigger_form_probe(form: &mut HarnessForm) -> UiAction {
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

pub(crate) fn submit_form(form: &mut HarnessForm) -> UiAction {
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

pub(crate) fn take_connect_form_model_picker(
    connect: &ConnectScreen,
    action: &UiAction,
) -> Option<crate::tui_app::overlay_state::ModelPickerState> {
    if !matches!(action, UiAction::OpenFormModelPicker) {
        return None;
    }
    use crate::tui_app::overlay_state::{ModelPickerState, ModelPickerTarget, non_empty};
    use crate::tui_app::text_input::TextInput;
    let form = connect.form.as_ref()?;
    let id = form.derived_id();
    let current_model = non_empty(form.default_model.value());
    let fallback_effort_options = form.probed_effort_options.clone();
    let mut model_effort_options = std::collections::BTreeMap::new();
    if let Some(model_id) = form.probed_effort_model.as_ref() {
        model_effort_options.insert(model_id.clone(), form.probed_effort_options.clone());
    }
    let mut model_efforts = std::collections::BTreeMap::new();
    if let Some(effort) = form
        .default_effort
        .clone()
        .filter(|effort| !effort.trim().is_empty())
    {
        let model_id = current_model
            .clone()
            .unwrap_or_else(|| DEFAULT_MODEL_EFFORT_KEY.to_owned());
        model_efforts.insert(model_id, effort);
    } else if let Some(effort) = form.probed_current_effort.clone() {
        let model_id = form
            .probed_effort_model
            .clone()
            .unwrap_or_else(|| DEFAULT_MODEL_EFFORT_KEY.to_owned());
        model_efforts.insert(model_id, effort);
    }
    let mut picker = ModelPickerState {
        title: t!(connect::FORM_PICK_MODEL_TITLE, id = id).into_owned(),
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
        target: ModelPickerTarget::FormDefaultModel,
        return_overlay: None,
    };
    picker.sync_effort_to_highlighted();
    Some(picker)
}
