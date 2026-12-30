use acpc_core::DEFAULT_MODEL_EFFORT_KEY;
use crossterm::event::{KeyCode, KeyEvent};

use rust_i18n::t;

use crate::strings::tiers;
use crate::tui_app::connect_state::ConnectScreen;
use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::{HarnessForm, HarnessFormRow};

pub(crate) fn handle_connect_form_key(connect: &mut ConnectScreen, key: KeyEvent) -> UiAction {
    let Some(form) = connect.form.as_mut() else {
        return UiAction::None;
    };
    match (form.focused, key.code) {
        (_, KeyCode::Down) => form.focused = form.step_row(1),
        (_, KeyCode::Up) => form.focused = form.step_row(-1),
        (HarnessFormRow::DefaultModel, KeyCode::Enter) if !form.probed_models.is_empty() => {
            return UiAction::OpenFormModelPicker;
        }
        (HarnessFormRow::LoadModels, KeyCode::Enter) => return load_models_of_form(form),
        (
            HarnessFormRow::Account,
            KeyCode::Enter | KeyCode::Char(' ') | KeyCode::Left | KeyCode::Right,
        ) => {
            form.fields.consumer_subscription = !form.fields.consumer_subscription;
        }
        (HarnessFormRow::Submit, KeyCode::Enter) => return submit_form(connect),
        (_, KeyCode::Enter) => form.focused = form.step_row(1),
        (row, _) => {
            if let Some(input) = form.text_input_mut(row) {
                input.handle_key(key);
                form.refused = false;
            }
        }
    }
    UiAction::None
}

pub(crate) fn load_models_of_form(form: &mut HarnessForm) -> UiAction {
    match form.to_harness() {
        Ok((id, harness)) => {
            form.status = None;
            UiAction::ProbeHarness {
                label: id,
                harness_id: form.saved.as_ref().map(|saved| saved.id.clone()),
                harness,
                in_form: true,
            }
        }
        Err(message) => {
            form.status = Some(Err(message));
            UiAction::None
        }
    }
}

pub(crate) fn submit_form(connect: &mut ConnectScreen) -> UiAction {
    let Some(form) = connect.form.as_mut().filter(|form| form.has_edits()) else {
        connect.form = None;
        return UiAction::None;
    };
    match form.to_harness() {
        Ok((id, harness)) => {
            form.status = None;
            UiAction::SaveHarness {
                original_id: form.saved.as_ref().map(|saved| saved.id.clone()),
                auto_detect: form.probed_models.is_empty() && form.starts_another_command(&harness),
                id,
                harness,
                discovered_models: form.probed_models.clone(),
                discovered_effort_model: form.probed_effort_model.clone(),
                discovered_effort_options: form.probed_effort_options.clone(),
                default_effort: form.fields.default_effort.clone(),
            }
        }
        Err(message) => {
            form.status = Some(Err(message));
            form.refused = true;
            UiAction::None
        }
    }
}

pub(crate) fn leave_form(connect: &mut ConnectScreen) -> Option<UiAction> {
    let form = connect.form.as_ref()?;
    if form.saved.is_some() && !form.refused {
        return Some(submit_form(connect));
    }
    connect.form = None;
    Some(UiAction::None)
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
    let current_model = non_empty(form.fields.default_model.value());
    let fallback_effort_options = form.probed_effort_options.clone();
    let mut model_effort_options = std::collections::BTreeMap::new();
    if let Some(model_id) = form.probed_effort_model.as_ref() {
        model_effort_options.insert(model_id.clone(), form.probed_effort_options.clone());
    }
    let mut model_efforts = std::collections::BTreeMap::new();
    if let Some(effort) = form
        .fields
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
        title: t!(tiers::PICKER_TITLE_DEFAULT, harness = id).into_owned(),
        harness_id: id,
        models: form.probed_models.clone(),
        current_model,
        effort_options: fallback_effort_options.clone(),
        fallback_effort_options,
        model_effort_options,
        model_efforts,
        probing_model: None,
        effort_selected: 0,
        effort_focused: false,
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
