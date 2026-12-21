use crate::tui_app::background::SetupSnapshot;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::{ToastKind, TuiState};

pub fn apply_harness_saved(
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
        if let Some(Overlay::Connect(connect)) = state.overlay.as_mut() {
            handled = true;
            if let Some(form) = connect.form.as_mut() {
                form.error = err.clone();
            } else {
                connect.status = format!("Save failed: {err}");
                connect.status_is_error = true;
            }
        } else if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
            handled = true;
            setup.status = format!("Save failed: {err}");
            setup.status_is_error = true;
        }
        if !handled {
            state.set_toast(format!("Save failed: {err}"), ToastKind::Error);
        }
        return;
    }
    state.cached_setup = Some(snapshot.clone());
    let load_error = snapshot.load_error.clone();
    let saved_msg = match note {
        Some(extra) => format!("Saved '{id}' ({extra})."),
        None => format!("Saved '{id}'."),
    };
    let mut handled = false;
    if let Some(Overlay::Connect(connect)) = state.overlay.as_mut() {
        handled = true;
        connect.form = None;
        connect.pending_consent = None;
        connect.apply_snapshot(snapshot);
        if let Some(error) = load_error {
            connect.status = format!("Client data load failed: {error}");
            connect.status_is_error = true;
        } else {
            connect.status = saved_msg.clone();
            connect.status_is_error = false;
        }
    } else if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
        handled = true;
        setup.apply_snapshot(
            snapshot,
            &state.harness,
            state.controls.current_model.as_deref(),
        );
        if let Some(error) = load_error {
            setup.status = format!("Setup data load failed: {error}");
            setup.status_is_error = true;
        } else {
            setup.status = saved_msg.clone();
            setup.status_is_error = false;
        }
    }
    if !handled {
        state.set_toast(saved_msg, ToastKind::Success);
    }
}

pub fn apply_harness_deleted(
    state: &mut TuiState,
    op_id: u64,
    id: String,
    snapshot: SetupSnapshot,
    error: Option<String>,
) {
    state.finish_pending_op(op_id);
    if let Some(err) = error {
        if let Some(Overlay::Connect(connect)) = state.overlay.as_mut() {
            connect.status = format!("Delete failed: {err}");
            connect.status_is_error = true;
        } else if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
            setup.status = format!("Delete failed: {err}");
            setup.status_is_error = true;
        } else {
            state.set_toast(format!("Delete failed: {err}"), ToastKind::Error);
        }
        return;
    }
    state.cached_setup = Some(snapshot.clone());
    let load_error = snapshot.load_error.clone();
    let mut removed_handled = false;
    if let Some(Overlay::Connect(connect)) = state.overlay.as_mut() {
        removed_handled = true;
        connect.apply_snapshot(snapshot);
        if let Some(error) = load_error {
            connect.status = format!("Client data load failed: {error}");
            connect.status_is_error = true;
        } else {
            connect.status = format!("Removed '{id}'.");
            connect.status_is_error = false;
        }
    } else if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
        removed_handled = true;
        setup.apply_snapshot(
            snapshot,
            &state.harness,
            state.controls.current_model.as_deref(),
        );
        if let Some(error) = load_error {
            setup.status = format!("Setup data load failed: {error}");
            setup.status_is_error = true;
        } else {
            setup.status = format!("Removed '{id}'.");
            setup.status_is_error = false;
        }
    }
    if !removed_handled {
        state.set_toast(format!("Removed '{id}'."), ToastKind::Info);
    }
}

pub fn apply_harness_model_updated(
    state: &mut TuiState,
    op_id: u64,
    id: String,
    model_id: Option<String>,
    snapshot: SetupSnapshot,
    error: Option<String>,
) {
    state.finish_pending_op(op_id);
    if let Some(err) = error {
        if let Some(Overlay::Connect(connect)) = state.overlay.as_mut() {
            connect.status = format!("Model update failed: {err}");
            connect.status_is_error = true;
        } else if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
            setup.status = format!("Model update failed: {err}");
            setup.status_is_error = true;
        } else {
            state.set_toast(format!("Model update failed: {err}"), ToastKind::Error);
        }
        return;
    }
    state.cached_setup = Some(snapshot.clone());
    let load_error = snapshot.load_error.clone();
    let desc = model_id.as_deref().unwrap_or("default");
    let mut model_handled = false;
    if let Some(Overlay::Connect(connect)) = state.overlay.as_mut() {
        model_handled = true;
        connect.apply_snapshot(snapshot);
        if let Some(error) = load_error {
            connect.status = format!("Client data load failed: {error}");
            connect.status_is_error = true;
        } else {
            connect.status = format!("'{id}' default model: {desc}");
            connect.status_is_error = false;
        }
    } else if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
        model_handled = true;
        setup.apply_snapshot(
            snapshot,
            &state.harness,
            state.controls.current_model.as_deref(),
        );
        if let Some(error) = load_error {
            setup.status = format!("Setup data load failed: {error}");
            setup.status_is_error = true;
        } else {
            setup.status = format!("'{id}' default model: {desc}");
            setup.status_is_error = false;
        }
    }
    if !model_handled {
        state.set_toast(format!("'{id}' model: {desc}"), ToastKind::Success);
    }
}
