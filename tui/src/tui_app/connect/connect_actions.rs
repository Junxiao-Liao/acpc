use std::path::Path;

use acpc_core::LocalEventStore;
use tokio::sync::mpsc;

use rust_i18n::t;

use crate::strings::connect;
use crate::tui_app::background::PendingOpKind;
use crate::tui_app::session_ops::{
    ResumeSessionRequest, SessionBgResult, StartSessionRequest, spawn_resume_session,
    spawn_start_session,
};
use crate::tui_app::state::TuiState;
use crate::tui_app::submitted_prompt::SubmittedPrompt;

pub(crate) fn spawn_connect_current(
    store: &LocalEventStore,
    local_cwd: &Path,
    state: &mut TuiState,
    sess_tx: &mpsc::UnboundedSender<SessionBgResult>,
    initial_prompt: Option<SubmittedPrompt>,
) -> bool {
    let model_id = None;
    if let Some(id) = state.session.logical_session_id {
        let (op_id, cancel) = state.start_pending_op(
            PendingOpKind::ConnectingSession,
            t!(connect::CONNECTING_SESSION),
        );
        spawn_resume_session(
            ResumeSessionRequest {
                op_id,
                store: store.clone(),
                logical_session_id: id,
                model_override: model_id,
                orchestration: state.session.orchestration.clone(),
                initial_prompt,
            },
            cancel,
            sess_tx.clone(),
        );
        return true;
    }
    if state.session.harness.is_empty() {
        return false;
    }
    let target = state.session.harness.clone();
    let (op_id, cancel) = state.start_pending_op(
        PendingOpKind::ConnectingSession,
        t!(connect::CONNECTING_TO, id = target),
    );
    spawn_start_session(
        store.clone(),
        StartSessionRequest {
            op_id,
            local_cwd: local_cwd.to_path_buf(),
            harness_id: Some(target.clone()),
            model_id,
            orchestration: state.session.orchestration.clone(),
            notice: t!(connect::CONNECTED_NOTICE, id = target).into_owned(),
            initial_prompt,
        },
        cancel,
        sess_tx.clone(),
    );
    true
}
