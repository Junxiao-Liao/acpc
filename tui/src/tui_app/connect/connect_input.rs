use std::collections::BTreeMap;

use acpc_core::{DEFAULT_MODEL_EFFORT_KEY, Harness, RegistryResolution};
use crossterm::event::{KeyCode, KeyEvent};

use rust_i18n::t;

use crate::strings::connect;
use crate::tui_app::connect_state::{ConnectPane, ConnectScreen};
use crate::tui_app::form_input_connect::handle_connect_form_key;
use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::{HarnessForm, Overlay};
use crate::tui_app::state::TuiState;

pub(crate) fn handle_connect_key(state: &mut TuiState, key: KeyEvent) -> UiAction {
    let Some(Overlay::Connect(mut connect)) = state.overlay.overlay.take() else {
        return UiAction::None;
    };

    if key.code == KeyCode::Esc {
        if connect.loading {
            state.overlay.overlay = Some(Overlay::Connect(connect));
            return UiAction::None;
        }
        if state.cancel_pending_op() {
            state.overlay.overlay = Some(Overlay::Connect(connect));
            return UiAction::None;
        }
        if connect.pending_consent.take().is_some() {
            state.overlay.overlay = Some(Overlay::Connect(connect));
            return UiAction::None;
        }
        if connect.pending_delete.take().is_some() {
            connect.status.clear();
            state.overlay.overlay = Some(Overlay::Connect(connect));
            return UiAction::None;
        }
        if connect.login.take().is_some() {
            state.overlay.overlay = Some(Overlay::Connect(connect));
            return UiAction::None;
        }
        if connect.form.take().is_some() {
            state.overlay.overlay = Some(Overlay::Connect(connect));
            return UiAction::None;
        }
        if connect.filtering {
            connect.filtering = false;
            state.overlay.overlay = Some(Overlay::Connect(connect));
            return UiAction::None;
        }
        if !connect.filter.is_empty() {
            connect.filter.clear();
            connect.right_selected = 0;
            connect.right_scroll = 0;
            state.overlay.overlay = Some(Overlay::Connect(connect));
            return UiAction::None;
        }
        if connect.first_run && connect.configured.is_empty() {
            state.overlay.overlay = Some(Overlay::Connect(connect));
            return UiAction::Quit;
        }
        return UiAction::None;
    }

    if connect.loading {
        state.overlay.overlay = Some(Overlay::Connect(connect));
        return UiAction::None;
    }

    if let Some((_, status)) = &connect.login {
        let finished = matches!(
            status,
            acpc_protocol::capabilities::HarnessLoginStatus::Succeeded { .. }
                | acpc_protocol::capabilities::HarnessLoginStatus::Failed { .. }
        );
        match key.code {
            KeyCode::Enter if finished => {
                connect.login = None;
            }
            KeyCode::Enter => {}
            _ => {}
        }
        state.overlay.overlay = Some(Overlay::Connect(connect));
        return UiAction::None;
    }

    if let Some(delete_id) = connect.pending_delete.clone() {
        let action = match key.code {
            KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => {
                connect.pending_delete = None;
                connect.status.clear();
                UiAction::DeleteHarness(delete_id)
            }
            KeyCode::Char('n') | KeyCode::Char('N') => {
                connect.pending_delete = None;
                connect.status.clear();
                UiAction::None
            }
            _ => UiAction::None,
        };
        state.overlay.overlay = Some(Overlay::Connect(connect));
        return action;
    }

    if let Some(consent) = connect.pending_consent.clone() {
        let action = match key.code {
            KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => {
                connect.pending_consent = None;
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
            KeyCode::Char('n') | KeyCode::Char('N') => {
                connect.pending_consent = None;
                UiAction::None
            }
            _ => UiAction::None,
        };
        state.overlay.overlay = Some(Overlay::Connect(connect));
        return action;
    }

    if connect.form.is_some() {
        let action = handle_connect_form_key(&mut connect, key);
        if let Some(mut picker) =
            crate::tui_app::form_input_connect::take_connect_form_model_picker(&connect, &action)
        {
            picker.return_overlay = Some(Box::new(Overlay::Connect(connect)));
            state.overlay.overlay = Some(Overlay::ModelPicker(Box::new(picker)));
            return UiAction::None;
        }
        state.overlay.overlay = Some(Overlay::Connect(connect));
        return action;
    }

    if connect.filtering {
        match key.code {
            KeyCode::Enter | KeyCode::Char('/') => {
                connect.filtering = false;
                connect.active_pane = ConnectPane::Registry;
                connect.clamp_selections();
            }
            _ => {
                connect.filter.handle_key(key);
                connect.right_selected = 0;
                connect.right_scroll = 0;
            }
        }
        state.overlay.overlay = Some(Overlay::Connect(connect));
        return UiAction::None;
    }

    let action = handle_connect_list_key(&mut connect, key);
    state.overlay.overlay = Some(Overlay::Connect(connect));
    action
}

fn handle_connect_list_key(connect: &mut ConnectScreen, key: KeyEvent) -> UiAction {
    match key.code {
        KeyCode::Left => {
            connect.active_pane = ConnectPane::Configured;
            UiAction::None
        }
        KeyCode::Right => {
            connect.active_pane = ConnectPane::Registry;
            UiAction::None
        }
        KeyCode::Char('/') => {
            connect.active_pane = ConnectPane::Registry;
            connect.filtering = true;
            UiAction::None
        }
        KeyCode::Char('n') => {
            connect.form = Some(Box::new(HarnessForm::empty()));
            UiAction::None
        }
        KeyCode::Char('s') => UiAction::SyncRegistry,
        KeyCode::Up => {
            move_selection(connect, -1);
            UiAction::None
        }
        KeyCode::Down => {
            move_selection(connect, 1);
            UiAction::None
        }
        KeyCode::PageUp => {
            move_selection(connect, -8);
            UiAction::None
        }
        KeyCode::PageDown => {
            move_selection(connect, 8);
            UiAction::None
        }
        KeyCode::Home => {
            move_selection(connect, isize::MIN / 2);
            UiAction::None
        }
        KeyCode::End => {
            move_selection(connect, isize::MAX / 2);
            UiAction::None
        }
        KeyCode::Char('e') => {
            let selected = connect
                .selected_configured()
                .map(|(id, harness)| (id.clone(), harness.clone()));
            if let Some((id, harness)) = selected {
                let models = connect.harness_models.get(&id).cloned().unwrap_or_default();
                let default_effort = connect.harness_model_efforts.get(&id).and_then(|efforts| {
                    harness
                        .default_model
                        .as_ref()
                        .and_then(|model| efforts.get(model))
                        .or_else(|| efforts.get(DEFAULT_MODEL_EFFORT_KEY))
                        .cloned()
                });
                connect.form = Some(Box::new(HarnessForm::from_existing(
                    &id,
                    &harness,
                    models,
                    default_effort,
                )));
            }
            UiAction::None
        }
        KeyCode::Char('p') => {
            if let Some((id, harness)) = connect.selected_configured() {
                return UiAction::ProbeHarness {
                    label: id.clone(),
                    harness_id: Some(id.clone()),
                    harness: harness.clone(),
                    in_form: false,
                };
            }
            UiAction::None
        }
        KeyCode::Char('l') => {
            let selected = connect
                .selected_configured()
                .map(|(id, harness)| (id.clone(), harness.login.is_some()));
            if let Some((id, has_login)) = selected {
                if has_login {
                    return UiAction::StartLogin(id);
                }
                connect.status = t!(connect::NO_LOGIN_COMMAND, id = id).into_owned();
                connect.status_is_error = true;
            }
            UiAction::None
        }
        KeyCode::Char('d') | KeyCode::Delete => {
            let selected = connect.selected_configured().map(|(id, _)| id.clone());
            if let Some(id) = selected {
                connect.pending_delete = Some(id.clone());
                connect.status = t!(connect::CONFIRM_DELETE, id = id).into_owned();
                connect.status_is_error = true;
            }
            UiAction::None
        }
        KeyCode::Enter => match connect.active_pane {
            ConnectPane::Configured => {
                if connect.left_selected == 0 {
                    connect.form = Some(Box::new(HarnessForm::empty()));
                    UiAction::None
                } else if connect.left_selected == 1 {
                    UiAction::SyncRegistry
                } else if let Some((id, _)) = connect.selected_configured() {
                    UiAction::SelectDefaultHarness(id.clone())
                } else {
                    UiAction::None
                }
            }
            ConnectPane::Registry => activate_registry_row(connect, connect.right_selected),
        },
        _ => UiAction::None,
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
    match &agent.resolution {
        RegistryResolution::LocalBinary { command, args } => {
            connect.pending_consent =
                Some(Box::new(crate::tui_app::overlay_state::RunnerConsent {
                    id: agent.id.clone(),
                    name: agent.name.clone(),
                    runner: t!(connect::RUNNER_LOCAL_BINARY).into_owned(),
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
            connect.pending_consent =
                Some(Box::new(crate::tui_app::overlay_state::RunnerConsent {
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
            connect.form = Some(Box::new(HarnessForm::prefill_from_registry(agent)));
            UiAction::None
        }
    }
}
