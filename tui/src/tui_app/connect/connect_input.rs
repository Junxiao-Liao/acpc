use std::collections::BTreeMap;

use acpc_core::{DEFAULT_MODEL_EFFORT_KEY, Harness, RegistryResolution};
use acpc_protocol::capabilities::HarnessLoginStatus;
use crossterm::event::{KeyCode, KeyEvent};

use rust_i18n::t;

use crate::strings::connect;
use crate::tui_app::connect_state::{ConnectPane, ConnectScreen};
use crate::tui_app::form_input_connect::{
    handle_connect_form_key, leave_form, take_connect_form_model_picker,
};
use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::{HarnessForm, Overlay, RunnerConsent, RunnerPackage};
use crate::tui_app::state::TuiState;

pub(crate) fn handle_connect_key(state: &mut TuiState, key: KeyEvent) -> UiAction {
    let Some(Overlay::Connect(mut connect)) = state.overlay.overlay.take() else {
        return UiAction::None;
    };
    let starts_something = key.code == KeyCode::Enter || !connect.status_is_error;
    if starts_something && connect.pending_delete.is_none() {
        connect.status.clear();
    }
    let action = if key.code == KeyCode::Esc {
        let Some(action) = close_connect_layer(state, &mut connect) else {
            return UiAction::None;
        };
        action
    } else if connect.loading {
        move_in_connect_lists(&mut connect, key.code);
        UiAction::None
    } else if let Some((_, status)) = &connect.login {
        if key.code == KeyCode::Enter && login_finished(status) {
            connect.login = None;
        }
        UiAction::None
    } else if let Some(harness_id) = connect.pending_delete.clone() {
        answer_delete_confirmation(&mut connect, harness_id, key.code)
    } else if connect.pending_consent.is_some() {
        answer_runner_consent(&mut connect, key.code)
    } else if connect.form.is_some() {
        if !state.pending_op_saves_harness() {
            return handle_connect_form_layer(state, connect, key);
        }
        UiAction::None
    } else if connect.filtering {
        handle_registry_filter_key(&mut connect, key)
    } else {
        handle_connect_list_key(&mut connect, key)
    };
    state.overlay.overlay = Some(Overlay::Connect(connect));
    action
}

fn close_connect_layer(state: &mut TuiState, connect: &mut ConnectScreen) -> Option<UiAction> {
    let was_saving = state.pending_op_saves_harness();
    if state.cancel_pending_op() {
        if let Some(form) = connect.form.as_mut() {
            form.refused |= was_saving;
        }
        return Some(UiAction::None);
    }
    if connect.pending_consent.take().is_some() {
        return Some(UiAction::None);
    }
    if connect.pending_delete.take().is_some() {
        connect.status.clear();
        return Some(UiAction::None);
    }
    if connect.login.take().is_some() {
        return Some(UiAction::None);
    }
    if let Some(action) = leave_form(connect) {
        return Some(action);
    }
    if connect.filtering || !connect.filter.is_empty() {
        connect.filtering = false;
        connect.filter.clear();
        connect.right_selected = 0;
        connect.right_scroll = 0;
        return Some(UiAction::None);
    }
    (connect.first_run && connect.configured.is_empty()).then_some(UiAction::Quit)
}

pub(crate) fn login_finished(status: &HarnessLoginStatus) -> bool {
    matches!(
        status,
        HarnessLoginStatus::Succeeded { .. } | HarnessLoginStatus::Failed { .. }
    )
}

fn confirmation_answer(code: KeyCode) -> Option<bool> {
    match code {
        KeyCode::Char('y' | 'Y') | KeyCode::Enter => Some(true),
        KeyCode::Char('n' | 'N') => Some(false),
        _ => None,
    }
}

fn answer_delete_confirmation(
    connect: &mut ConnectScreen,
    harness_id: String,
    code: KeyCode,
) -> UiAction {
    let Some(confirmed) = confirmation_answer(code) else {
        return UiAction::None;
    };
    connect.pending_delete = None;
    connect.status.clear();
    if confirmed {
        UiAction::DeleteHarness(harness_id)
    } else {
        UiAction::None
    }
}

fn answer_runner_consent(connect: &mut ConnectScreen, code: KeyCode) -> UiAction {
    let Some(confirmed) = confirmation_answer(code) else {
        return UiAction::None;
    };
    let Some(consent) = connect.pending_consent.take().filter(|_| confirmed) else {
        return UiAction::None;
    };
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
        discovered_effort_model: None,
        discovered_effort_options: Vec::new(),
        default_effort: None,
        auto_detect: false,
    }
}

fn handle_connect_form_layer(
    state: &mut TuiState,
    mut connect: Box<ConnectScreen>,
    key: KeyEvent,
) -> UiAction {
    let action = handle_connect_form_key(&mut connect, key);
    if let Some(mut picker) = take_connect_form_model_picker(&connect, &action) {
        picker.return_overlay = Some(Box::new(Overlay::Connect(connect)));
        state.overlay.overlay = Some(Overlay::ModelPicker(Box::new(picker)));
        return UiAction::None;
    }
    state.overlay.overlay = Some(Overlay::Connect(connect));
    action
}

fn handle_registry_filter_key(connect: &mut ConnectScreen, key: KeyEvent) -> UiAction {
    match key.code {
        KeyCode::Enter => {
            connect.filtering = false;
            return activate_registry_row(connect, connect.right_selected);
        }
        KeyCode::Up | KeyCode::Down | KeyCode::PageUp | KeyCode::PageDown => {
            move_in_connect_lists(connect, key.code);
        }
        _ => {
            connect.filter.handle_key(key);
            connect.right_selected = 0;
            connect.right_scroll = 0;
        }
    }
    UiAction::None
}

fn selection_delta(code: KeyCode) -> Option<isize> {
    match code {
        KeyCode::Up => Some(-1),
        KeyCode::Down => Some(1),
        KeyCode::PageUp => Some(-8),
        KeyCode::PageDown => Some(8),
        KeyCode::Home => Some(isize::MIN / 2),
        KeyCode::End => Some(isize::MAX / 2),
        _ => None,
    }
}

fn move_in_connect_lists(connect: &mut ConnectScreen, code: KeyCode) -> bool {
    match (code, selection_delta(code)) {
        (_, Some(delta)) => move_selection(connect, delta),
        (KeyCode::Left, None) => connect.active_pane = ConnectPane::Configured,
        (KeyCode::Right, None) => connect.active_pane = ConnectPane::Registry,
        _ => return false,
    }
    true
}

fn handle_connect_list_key(connect: &mut ConnectScreen, key: KeyEvent) -> UiAction {
    if move_in_connect_lists(connect, key.code) {
        return UiAction::None;
    }
    match key.code {
        KeyCode::Char('s') => return UiAction::SyncRegistry,
        KeyCode::Char('p') => return probe_selected_client(connect),
        KeyCode::Char('l') => return login_selected_client(connect),
        KeyCode::Enter => return activate_selected_row(connect),
        KeyCode::Char('/') => {
            connect.active_pane = ConnectPane::Registry;
            connect.filtering = true;
        }
        KeyCode::Char('n') => connect.form = Some(Box::new(HarnessForm::empty())),
        KeyCode::Char('e') => edit_selected_client(connect),
        KeyCode::Char('d') | KeyCode::Delete => request_client_deletion(connect),
        _ => {}
    }
    UiAction::None
}

fn edit_selected_client(connect: &mut ConnectScreen) {
    let Some((id, harness)) = connect.selected_configured() else {
        return;
    };
    let models = connect.harness_models.get(id).cloned().unwrap_or_default();
    let default_effort = connect.harness_model_efforts.get(id).and_then(|efforts| {
        harness
            .default_model
            .as_ref()
            .and_then(|model| efforts.get(model))
            .or_else(|| efforts.get(DEFAULT_MODEL_EFFORT_KEY))
            .cloned()
    });
    let form = HarnessForm::from_existing(id, harness, models, default_effort);
    connect.form = Some(Box::new(form));
}

fn probe_selected_client(connect: &ConnectScreen) -> UiAction {
    connect
        .selected_configured()
        .map_or(UiAction::None, |(id, harness)| UiAction::ProbeHarness {
            label: id.clone(),
            harness_id: Some(id.clone()),
            harness: harness.clone(),
            in_form: false,
        })
}

fn login_selected_client(connect: &mut ConnectScreen) -> UiAction {
    let Some((id, harness)) = connect.selected_configured() else {
        return UiAction::None;
    };
    if harness.login.is_some() {
        return UiAction::StartLogin(id.clone());
    }
    connect.status = t!(connect::NO_LOGIN_COMMAND, id = id).into_owned();
    connect.status_is_error = true;
    UiAction::None
}

fn request_client_deletion(connect: &mut ConnectScreen) {
    let Some((id, _)) = connect.selected_configured().cloned() else {
        return;
    };
    connect.status = t!(connect::CONFIRM_DELETE, id = id).into_owned();
    connect.status_is_error = true;
    connect.pending_delete = Some(id);
}

fn activate_selected_row(connect: &mut ConnectScreen) -> UiAction {
    if connect.active_pane == ConnectPane::Registry {
        return activate_registry_row(connect, connect.right_selected);
    }
    match connect.left_selected {
        0 => {
            connect.form = Some(Box::new(HarnessForm::empty()));
            UiAction::None
        }
        1 => UiAction::SyncRegistry,
        _ => connect
            .selected_configured()
            .map_or(UiAction::None, |(id, _)| {
                UiAction::SelectDefaultHarness(id.clone())
            }),
    }
}

fn move_selection(connect: &mut ConnectScreen, delta: isize) {
    match connect.active_pane {
        ConnectPane::Configured => {
            let max = (2 + connect.configured.len()).saturating_sub(1);
            connect.left_selected = if delta < 0 {
                connect.left_selected.saturating_sub(delta.unsigned_abs())
            } else {
                connect
                    .left_selected
                    .saturating_add(delta as usize)
                    .min(max)
            };
            if connect.left_selected < connect.left_scroll {
                connect.left_scroll = connect.left_selected;
            }
            let visible = 8;
            if connect.left_selected >= connect.left_scroll + visible {
                connect.left_scroll = connect.left_selected + 1 - visible;
            }
        }
        ConnectPane::Registry => {
            let max = connect.filtered_registry().len().saturating_sub(1);
            connect.right_selected = if delta < 0 {
                connect.right_selected.saturating_sub(delta.unsigned_abs())
            } else {
                connect
                    .right_selected
                    .saturating_add(delta as usize)
                    .min(max)
            };
            if connect.right_selected < connect.right_scroll {
                connect.right_scroll = connect.right_selected;
            }
            let visible = 8;
            if connect.right_selected >= connect.right_scroll + visible {
                connect.right_scroll = connect.right_selected + 1 - visible;
            }
        }
    }
}

pub(crate) fn activate_registry_row(connect: &mut ConnectScreen, index: usize) -> UiAction {
    let reg_list: Vec<_> = connect.filtered_registry().into_iter().cloned().collect();
    let Some(agent) = reg_list.get(index) else {
        return UiAction::None;
    };
    if let Some(position) = connect
        .configured
        .iter()
        .position(|(id, _)| *id == agent.id)
    {
        connect.active_pane = ConnectPane::Configured;
        connect.left_selected = position + 2;
        return UiAction::None;
    }
    match &agent.resolution {
        RegistryResolution::LocalBinary { command, args } => {
            connect.pending_consent = Some(Box::new(RunnerConsent {
                id: agent.id.clone(),
                name: agent.name.clone(),
                package: None,
                command: command.clone(),
                args: args.clone(),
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
            connect.pending_consent = Some(Box::new(RunnerConsent {
                id: agent.id.clone(),
                name: agent.name.clone(),
                package: Some(RunnerPackage {
                    runner: runner.clone(),
                    name: package.clone(),
                    runner_available: *runner_available,
                }),
                command: command.clone(),
                args: args.clone(),
            }));
            UiAction::None
        }
        RegistryResolution::Unavailable { .. } => {
            connect.form = Some(Box::new(HarnessForm::prefill_from_registry(agent)));
            UiAction::None
        }
    }
}
