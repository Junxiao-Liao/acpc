use rust_i18n::t;

use super::bg_results_setup::{show_changed_setup, show_setup_status};
use crate::strings::app;
use crate::tui_app::background::SetupSnapshot;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::{ToastKind, TuiState};

pub(super) fn apply_harness_saved(
    state: &mut TuiState,
    op_id: u64,
    id: &str,
    snapshot: SetupSnapshot,
    note: Option<String>,
    problem: Option<String>,
) {
    let is_current = state.finish_pending_op(op_id);
    let (message, kind) = match (problem, note) {
        (Some(problem), _) => (
            t!(app::SAVED_WITH_PROBLEM, id = id, problem = problem),
            ToastKind::Error,
        ),
        (None, Some(extra)) => (
            t!(app::SAVED_WITH_NOTE, id = id, note = extra),
            ToastKind::Success,
        ),
        (None, None) => (t!(app::SAVED_ID, id = id), ToastKind::Success),
    };
    if is_current && let Some(Overlay::Setup(setup)) = state.overlay.overlay.as_mut() {
        setup.connect.form = None;
        setup.connect.pending_consent = None;
    }
    show_changed_setup(state, snapshot, message.into_owned(), kind);
    if is_current && let Some(Overlay::Setup(setup)) = state.overlay.overlay.as_mut() {
        setup.connect.select_configured(id);
    }
}

pub(super) fn show_save_failure(state: &mut TuiState, op_id: u64, error: String) {
    if state.finish_pending_op(op_id)
        && let Some(Overlay::Setup(setup)) = state.overlay.overlay.as_mut()
        && let Some(form) = setup.connect.form.as_mut()
    {
        form.status = Some(Err(error));
        form.refused = true;
        return;
    }
    show_setup_status(
        state,
        t!(app::SAVE_FAILED, error = error).into_owned(),
        ToastKind::Error,
    );
}

pub(super) fn apply_harness_deleted(
    state: &mut TuiState,
    op_id: u64,
    id: &str,
    snapshot: SetupSnapshot,
    error: Option<String>,
) {
    state.finish_pending_op(op_id);
    if let Some(error) = error {
        show_setup_status(
            state,
            t!(app::DELETE_FAILED, error = error).into_owned(),
            ToastKind::Error,
        );
        return;
    }
    if state.session.harness == id && state.session.logical_session_id.is_none() {
        state.session.harness.clear();
        state.session.controls.current_model = None;
    }
    let message = t!(app::REMOVED, id = id).into_owned();
    show_changed_setup(state, snapshot, message, ToastKind::Info);
}
