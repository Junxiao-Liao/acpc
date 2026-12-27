use acpc_core::RegistryCatalogSnapshot;
use rust_i18n::t;

use crate::strings::{app, connect, tiers};
use crate::tui_app::background::SetupSnapshot;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::{ToastKind, TuiState};

pub(super) fn show_setup_status(state: &mut TuiState, message: String, kind: ToastKind) {
    let is_error = kind == ToastKind::Error;
    match state.overlay.overlay.as_mut() {
        Some(Overlay::Connect(connect)) => {
            connect.status = message;
            connect.status_is_error = is_error;
        }
        Some(Overlay::Tiers(screen)) => {
            screen.status = message;
            screen.status_is_error = is_error;
        }
        _ => state.set_toast(message, kind),
    }
}

fn remember_setup(state: &mut TuiState, snapshot: &SetupSnapshot) {
    if state.session.harness.is_empty()
        && let Some(lead) = snapshot.lead_harness()
    {
        lead.clone_into(&mut state.session.harness);
        state.session.controls.current_model = snapshot.lead_model(lead).map(str::to_owned);
    }
    state.session.cached_setup = Some(snapshot.clone());
}

pub(super) fn show_changed_setup(
    state: &mut TuiState,
    snapshot: SetupSnapshot,
    message: String,
    kind: ToastKind,
) {
    remember_setup(state, &snapshot);
    let load_error = snapshot.load_error.clone();
    match state.overlay.overlay.as_mut() {
        Some(Overlay::Connect(connect)) => {
            connect.apply_snapshot(snapshot);
            connect.status_is_error = load_error.is_some() || kind == ToastKind::Error;
            connect.status = load_error.map_or(message, |error| {
                t!(connect::DATA_LOAD_FAILED, error = error).into_owned()
            });
        }
        Some(Overlay::Tiers(screen)) => {
            screen.apply_snapshot(snapshot, &state.session.harness);
            screen.status_is_error = load_error.is_some() || kind == ToastKind::Error;
            screen.status = load_error.map_or(message, |error| {
                t!(tiers::CONFIG_LOAD_FAILED, error = error).into_owned()
            });
        }
        _ => state.set_toast(message, kind),
    }
}

pub(super) fn apply_registry_synced(
    state: &mut TuiState,
    outcome: Result<(RegistryCatalogSnapshot, SetupSnapshot), String>,
) {
    match outcome {
        Ok((catalog, snapshot)) => {
            let message = t!(app::SYNCED_AGENTS, count = catalog.agents.len()).into_owned();
            show_changed_setup(state, snapshot, message, ToastKind::Success);
        }
        Err(error) => show_setup_status(
            state,
            t!(app::REGISTRY_SYNC_FAILED, error = error).into_owned(),
            ToastKind::Error,
        ),
    }
}

pub(super) fn apply_setup_loaded(state: &mut TuiState, snapshot: SetupSnapshot) {
    remember_setup(state, &snapshot);
    if snapshot.load_error.is_none() {
        state.follow_saved_tiers(&snapshot.settings);
    }
    let active_harness = state.session.harness.as_str();
    let load_error = snapshot.load_error.clone();
    match state.overlay.overlay.as_mut() {
        Some(Overlay::Connect(connect)) => {
            connect.apply_snapshot(snapshot);
            if let Some(error) = load_error {
                connect.status = t!(connect::DATA_LOAD_FAILED, error = error).into_owned();
                connect.status_is_error = true;
            }
        }
        Some(Overlay::Tiers(screen)) => {
            screen.apply_snapshot(snapshot, active_harness);
            if let Some(error) = load_error {
                screen.status = t!(tiers::CONFIG_LOAD_FAILED, error = error).into_owned();
                screen.status_is_error = true;
            }
        }
        Some(Overlay::ModelPicker(picker)) => {
            match picker.return_overlay.as_mut().map(Box::as_mut) {
                Some(Overlay::Connect(connect)) => connect.apply_snapshot(snapshot),
                Some(Overlay::Tiers(screen)) => screen.apply_snapshot(snapshot, active_harness),
                _ => {}
            }
        }
        _ => {}
    }
}
