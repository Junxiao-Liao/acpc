use std::path::Path;

use acpc_core::LocalEventStore;
use tokio::sync::mpsc;

use rust_i18n::t;

use crate::strings::connect;
use crate::tui_app::background::PendingOpKind;
use crate::tui_app::session_ops::{SessionBgResult, spawn_resume_session, spawn_start_session};
use crate::tui_app::state::TuiState;
use crate::tui_app::submitted_prompt::SubmittedPrompt;

pub(crate) fn spawn_connect_current(
    store: &LocalEventStore,
    local_cwd: &Path,
    state: &mut TuiState,
    sess_tx: &mpsc::UnboundedSender<SessionBgResult>,
    initial_prompt: Option<SubmittedPrompt>,
) -> bool {
    if let Some(id) = state.session.logical_session_id {
        let op = state.start_launch(
            PendingOpKind::ConnectingSession,
            t!(connect::CONNECTING_SESSION),
            store,
            sess_tx,
            initial_prompt,
        );
        spawn_resume_session(op, id, None);
        return true;
    }
    if state.session.harness.is_empty() {
        return false;
    }
    let target = state.session.harness.clone();
    let op = state.start_launch(
        PendingOpKind::ConnectingSession,
        t!(connect::CONNECTING_TO, id = target),
        store,
        sess_tx,
        initial_prompt,
    );
    let notice = t!(connect::CONNECTED_NOTICE, id = target).into_owned();
    spawn_start_session(op, local_cwd.to_path_buf(), Some(target), None, notice);
    true
}
