use rust_i18n::t;

use crate::strings::{app, connect, tiers};
use crate::tui_app::background::SetupSnapshot;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::{ToastKind, TuiState};

pub(crate) fn apply_harness_saved(
    state: &mut TuiState,
    op_id: u64,
    id: String,
    snapshot: SetupSnapshot,
    note: Option<String>,
    error: Option<String>,
) {
    state.finish_pending_op(op_id);
    if let Some(err) = error {
        let mut handled = false;
        if let Some(Overlay::Connect(connect)) = state.overlay.overlay.as_mut() {
            handled = true;
            if let Some(form) = connect.form.as_mut() {
                form.error = err.clone();
            } else {
                connect.status = t!(app::SAVE_FAILED, error = err).into_owned();
                connect.status_is_error = true;
            }
        } else if let Some(Overlay::Tiers(screen)) = state.overlay.overlay.as_mut() {
            handled = true;
            screen.status = t!(app::SAVE_FAILED, error = err).into_owned();
            screen.status_is_error = true;
        }
        if !handled {
            state.set_toast(
                t!(app::SAVE_FAILED, error = err).into_owned(),
                ToastKind::Error,
            );
        }
        return;
    }
    state.session.cached_setup = Some(snapshot.clone());
    let load_error = snapshot.load_error.clone();
    let saved_msg = match note {
        Some(extra) => t!(app::SAVED_WITH_NOTE, id = id, note = extra).into_owned(),
        None => t!(app::SAVED_ID, id = id).into_owned(),
    };
    let mut handled = false;
    if let Some(Overlay::Connect(connect)) = state.overlay.overlay.as_mut() {
        handled = true;
        connect.form = None;
        connect.pending_consent = None;
        connect.apply_snapshot(snapshot);
        if let Some(error) = load_error {
            connect.status = t!(connect::DATA_LOAD_FAILED, error = error).into_owned();
            connect.status_is_error = true;
        } else {
            connect.status = saved_msg.clone();
            connect.status_is_error = false;
        }
    } else if let Some(Overlay::Tiers(screen)) = state.overlay.overlay.as_mut() {
        handled = true;
        screen.apply_snapshot(snapshot, &state.session.harness);
        if let Some(error) = load_error {
            screen.status = t!(tiers::CONFIG_LOAD_FAILED, error = error).into_owned();
            screen.status_is_error = true;
        } else {
            screen.status = saved_msg.clone();
            screen.status_is_error = false;
        }
    }
    if !handled {
        state.set_toast(saved_msg, ToastKind::Success);
    }
}

pub(crate) fn apply_harness_deleted(
    state: &mut TuiState,
    op_id: u64,
    id: String,
    snapshot: SetupSnapshot,
    error: Option<String>,
) {
    state.finish_pending_op(op_id);
    if let Some(err) = error {
        if let Some(Overlay::Connect(connect)) = state.overlay.overlay.as_mut() {
            connect.status = t!(app::DELETE_FAILED, error = err).into_owned();
            connect.status_is_error = true;
        } else if let Some(Overlay::Tiers(screen)) = state.overlay.overlay.as_mut() {
            screen.status = t!(app::DELETE_FAILED, error = err).into_owned();
            screen.status_is_error = true;
        } else {
            state.set_toast(
                t!(app::DELETE_FAILED, error = err).into_owned(),
                ToastKind::Error,
            );
        }
        return;
    }
    state.session.cached_setup = Some(snapshot.clone());
    let load_error = snapshot.load_error.clone();
    let mut removed_handled = false;
    if let Some(Overlay::Connect(connect)) = state.overlay.overlay.as_mut() {
        removed_handled = true;
        connect.apply_snapshot(snapshot);
        if let Some(error) = load_error {
            connect.status = t!(connect::DATA_LOAD_FAILED, error = error).into_owned();
            connect.status_is_error = true;
        } else {
            connect.status = t!(app::REMOVED, id = id).into_owned();
            connect.status_is_error = false;
        }
    } else if let Some(Overlay::Tiers(screen)) = state.overlay.overlay.as_mut() {
        removed_handled = true;
        screen.apply_snapshot(snapshot, &state.session.harness);
        if let Some(error) = load_error {
            screen.status = t!(tiers::CONFIG_LOAD_FAILED, error = error).into_owned();
            screen.status_is_error = true;
        } else {
            screen.status = t!(app::REMOVED, id = id).into_owned();
            screen.status_is_error = false;
        }
    }
    if !removed_handled {
        state.set_toast(t!(app::REMOVED, id = id).into_owned(), ToastKind::Info);
    }
}
