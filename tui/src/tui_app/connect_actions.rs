use std::path::Path;

use acpc_core::LocalEventStore;
use tokio::sync::mpsc;

use crate::tui_app::background::PendingOpKind;
use crate::tui_app::session_ops::{
    SessionBgResult, StartSessionRequest, spawn_resume_session, spawn_start_session,
};
use crate::tui_app::state::TuiState;

pub fn spawn_connect_current(
    store: &LocalEventStore,
    local_cwd: &Path,
    state: &mut TuiState,
    sess_tx: &mpsc::UnboundedSender<SessionBgResult>,
    initial_prompt: Option<String>,
    import_native: Option<String>,
) -> bool {
    let model_id = state.controls.current_model.clone();
    if import_native.is_none()
        && let Some(id) = state.logical_session_id
    {
        let (op_id, cancel) =
            state.start_pending_op(PendingOpKind::ConnectingSession, "Connecting session...");
        spawn_resume_session(
            op_id,
            store.clone(),
            id,
            model_id,
            state.orchestration.clone(),
            initial_prompt,
            cancel,
            sess_tx.clone(),
        );
        return true;
    }
    if state.harness.is_empty() {
        return false;
    }
    let target = state.harness.clone();
    let (op_id, cancel) = state.start_pending_op(
        PendingOpKind::ConnectingSession,
        format!("Connecting to '{target}'..."),
    );
    spawn_start_session(
        store.clone(),
        StartSessionRequest {
            op_id,
            local_cwd: local_cwd.to_path_buf(),
            harness_id: Some(target.clone()),
            model_id,
            import_native,
            orchestration: state.orchestration.clone(),
            notice: format!("Connected to '{target}'."),
            initial_prompt,
        },
        cancel,
        sess_tx.clone(),
    );
    true
}
