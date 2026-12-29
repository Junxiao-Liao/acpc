use std::path::Path;

use acpc_core::LocalEventStore;
use tokio::sync::mpsc;

use rust_i18n::t;

use crate::strings::connect;
use crate::tui_app::session_ops::{
    ResumeFolder, SessionBgResult, spawn_branch_session, spawn_resume_session, spawn_start_session,
};
use crate::tui_app::state::TuiState;

pub(crate) fn spawn_connect_current(
    store: &LocalEventStore,
    local_cwd: &Path,
    state: &mut TuiState,
    sess_tx: &mpsc::UnboundedSender<SessionBgResult>,
) -> bool {
    if let Some((branch, point)) = state
        .session
        .logical_session_id
        .zip(state.session.branch_point)
    {
        let harness = state.session.harness.clone();
        let label = t!(connect::CONNECTING_TO, id = harness);
        let op = state.start_launch(Some(harness.clone()), label, store, sess_tx);
        let folder = state.session.local_cwd.clone();
        spawn_branch_session(op, branch, point, harness, folder);
        return true;
    }
    if let Some(id) = state.session.logical_session_id {
        let harness = Some(state.session.harness.clone())
            .filter(|harness| !harness.is_empty() && state.shows_conversation(id));
        let op = state.start_launch(None, t!(connect::CONNECTING_SESSION), store, sess_tx);
        let folder = ResumeFolder::SavedOr(local_cwd.to_path_buf());
        spawn_resume_session(op, id, None, harness, folder);
        return true;
    }
    if state.session.harness.is_empty() {
        return false;
    }
    let target = state.session.harness.clone();
    let op = state.start_launch(
        Some(target.clone()),
        t!(connect::CONNECTING_TO, id = target),
        store,
        sess_tx,
    );
    let notice = t!(connect::CONNECTED_NOTICE, id = target).into_owned();
    let model = state.session.model_named_on_command_line.clone();
    spawn_start_session(op, local_cwd.to_path_buf(), Some(target), model, notice);
    true
}
