use std::collections::BTreeMap;

use acpc_core::{DEFAULT_MODEL_EFFORT_KEY, Harness, HarnessDeletionImpact, RegistryResolution};
use crossterm::event::{KeyCode, KeyEvent};

use rust_i18n::t;

use crate::strings::connect;
use crate::tui_app::connect_state::{ConnectPane, ConnectScreen};
use crate::tui_app::form_input_connect::{
    handle_connect_form_key, leave_form, take_connect_form_model_picker,
};
use crate::tui_app::input::{UiAction, delete_confirmation_answer};
use crate::tui_app::overlay_state::{HarnessForm, Overlay, RunnerConsent, SetupOverlay};
use crate::tui_app::state::TuiState;
use crate::tui_app::tiers_input::apply_closed_tiers;

pub(crate) fn handle_connect_key(state: &mut TuiState, key: KeyEvent) -> UiAction {
    let Some(Overlay::Setup(mut setup)) = state.overlay.overlay.take() else {
        return UiAction::None;
    };
    let starts_something = key.code == KeyCode::Enter || !setup.connect.status_is_error;
    if starts_something && setup.connect.pending_delete.is_none() {
        setup.connect.status.clear();
    }
    let action = if key.code == KeyCode::Esc {
        let Some(action) = close_connect_layer(state, &mut setup.connect) else {
            return apply_closed_tiers(state, Box::new(setup.tiers));
        };
        action
    } else if setup.connect.loading {
        move_in_connect_lists(&mut setup.connect, key.code);
        UiAction::None
    } else if let Some((_, status)) = &setup.connect.login {
        if key.code == KeyCode::Enter && status.finished() {
            setup.connect.login = None;
        }
        UiAction::None
    } else if let Some(harness_id) = setup.connect.pending_delete.clone() {
        answer_delete_confirmation(&mut setup.connect, harness_id, key.code)
    } else if setup.connect.pending_consent.is_some() {
        answer_runner_consent(&mut setup.connect, key.code)
    } else if setup.connect.form.is_some() {
        if !state.pending_op_saves_harness() {
            return handle_connect_form_layer(state, setup, key);
        }
        UiAction::None
    } else if setup.connect.filtering {
        handle_registry_filter_key(&mut setup.connect, key)
    } else {
        handle_connect_list_key(&mut setup.connect, key)
    };
    state.overlay.overlay = Some(Overlay::Setup(setup));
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
        return Some(UiAction::CancelLogin);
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

fn runner_consent_answer(code: KeyCode) -> Option<bool> {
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
    let Some(confirmed) = delete_confirmation_answer(code) else {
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
    let Some(confirmed) = runner_consent_answer(code) else {
        return UiAction::None;
    };
    let Some(consent) = connect.pending_consent.take().filter(|_| confirmed) else {
        return UiAction::None;
    };
    save_registry_harness(consent.id, consent.command, consent.args)
}

fn save_registry_harness(id: String, command: String, args: Vec<String>) -> UiAction {
    UiAction::SaveHarness {
        original_id: None,
        id,
        harness: Harness {
            command,
            args,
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
    mut setup: Box<SetupOverlay>,
    key: KeyEvent,
) -> UiAction {
    let action = handle_connect_form_key(&mut setup.connect, key);
    if let Some(mut picker) = take_connect_form_model_picker(&setup.connect, &action) {
        picker.return_overlay = Some(Box::new(Overlay::Setup(setup)));
        state.overlay.overlay = Some(Overlay::ModelPicker(Box::new(picker)));
        return UiAction::None;
    }
    state.overlay.overlay = Some(Overlay::Setup(setup));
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
            if !connect.registry_agents.is_empty() {
                connect.active_pane = ConnectPane::Registry;
                connect.filtering = true;
            }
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

fn deletion_impact_summary(impact: &HarnessDeletionImpact) -> Option<String> {
    let mut parts = Vec::new();
    if impact.tier_candidates == 1 {
        parts.push(t!(connect::IMPACT_ONE_CANDIDATE).into_owned());
    } else if impact.tier_candidates > 1 {
        parts.push(t!(connect::IMPACT_CANDIDATES, count = impact.tier_candidates).into_owned());
    }
    if impact.concurrency_limits == 1 {
        parts.push(t!(connect::IMPACT_ONE_LIMIT).into_owned());
    } else if impact.concurrency_limits > 1 {
        parts.push(t!(connect::IMPACT_LIMITS, count = impact.concurrency_limits).into_owned());
    }
    if impact.fusion_profiles == 1 {
        parts.push(t!(connect::IMPACT_ONE_PROFILE).into_owned());
    } else if impact.fusion_profiles > 1 {
        parts.push(t!(connect::IMPACT_PROFILES, count = impact.fusion_profiles).into_owned());
    }
    if impact.is_lead_harness {
        parts.push(t!(connect::IMPACT_LEAD_HARNESS).into_owned());
    }
    if impact.is_handoff_summarize_harness {
        parts.push(t!(connect::IMPACT_HANDOFF_SUMMARIZER).into_owned());
    }
    (!parts.is_empty()).then(|| parts.join(", "))
}

fn request_client_deletion(connect: &mut ConnectScreen) {
    let Some((id, _)) = connect.selected_configured().cloned() else {
        return;
    };
    let impact = connect
        .settings
        .harness_deletion_impact(&id, &connect.profiles);
    connect.status = match deletion_impact_summary(&impact) {
        Some(summary) => t!(connect::CONFIRM_DELETE_IMPACT, id = id, impact = summary).into_owned(),
        None => t!(connect::CONFIRM_DELETE, id = id).into_owned(),
    };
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
            save_registry_harness(agent.id.clone(), command.clone(), args.clone())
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
                runner: runner.clone(),
                package: package.clone(),
                runner_available: *runner_available,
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
