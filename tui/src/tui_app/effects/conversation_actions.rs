use acpc_core::LocalEventStore;
use tokio::sync::mpsc;

use rust_i18n::t;

use crate::remote_bridge::LiveBridge;
use crate::strings::app;
use crate::tui_app::background::PendingOpKind;
use crate::tui_app::history_actions;
use crate::tui_app::session_ops::{
    ActiveSession, ForkSessionRequest, SessionBgResult, spawn_fork_session,
};
use crate::tui_app::state::{ToastKind, TuiState};

pub(crate) async fn fork_session(
    active: &mut Option<ActiveSession>,
    store: &LocalEventStore,
    bridge: &mut Option<LiveBridge>,
    sess_tx: &mpsc::UnboundedSender<SessionBgResult>,
    state: &mut TuiState,
    up_to_seq: Option<i64>,
) {
    let Some(live) = active.as_ref() else {
        state.set_toast(t!(app::CONNECT_BEFORE_FORK).into_owned(), ToastKind::Info);
        return;
    };
    if history_actions::busy_active(active).await {
        history_actions::busy_toast(state);
        return;
    }
    let source = live.logical_session_id;
    let cwd = state.session.local_cwd.clone();
    history_actions::shutdown_replacement(active, bridge, state).await;
    let (op_id, cancel) = state.start_pending_op(
        PendingOpKind::ResumingSession,
        t!(app::OP_FORKING).into_owned(),
    );
    spawn_fork_session(
        ForkSessionRequest {
            op_id,
            store: store.clone(),
            source_session_id: source,
            up_to_seq,
            local_cwd: cwd,
            orchestration: state.session.orchestration.clone(),
            initial_prompt: None,
        },
        cancel,
        sess_tx.clone(),
    );
}

pub(crate) async fn open_tree(
    active: &Option<ActiveSession>,
    store: &LocalEventStore,
    state: &mut TuiState,
) {
    if history_actions::busy_active(active).await {
        history_actions::busy_toast(state);
        return;
    }
    crate::tui_app::tree_overlay::open_tree_overlay(active, store, state).await;
}

pub(crate) async fn export_transcript(
    state: &mut TuiState,
    active: Option<&ActiveSession>,
    store: &LocalEventStore,
    path: Option<String>,
) {
    let Some(live) = active else {
        state.set_toast(t!(app::CONNECT_BEFORE_EXPORT).into_owned(), ToastKind::Info);
        return;
    };
    let short = live.logical_session_id.to_string()[..8].to_owned();
    let relative = path.unwrap_or_else(|| format!("acpc-session-{short}.md"));
    if crate::terminal_export::validate_export_path(&relative).is_err() {
        state.set_toast(
            t!(app::EXPORT_PATH_WORKSPACE).into_owned(),
            ToastKind::Error,
        );
        return;
    }
    let rendered =
        match crate::terminal_export::render_transcript_markdown(store, live.logical_session_id)
            .await
        {
            Ok(rendered) => rendered,
            Err(error) => {
                state.set_toast(
                    t!(app::EXPORT_FAILED, error = error).into_owned(),
                    ToastKind::Error,
                );
                return;
            }
        };
    let target = state.session.local_cwd.join(&relative);
    match crate::export_file::write_bounded_export(&target, &rendered) {
        Ok(()) => {
            state.set_toast(
                t!(app::EXPORTED_TOAST, path = relative).into_owned(),
                ToastKind::Success,
            );
        }
        Err(error) => {
            state.set_toast(
                t!(app::EXPORT_FAILED, error = error).into_owned(),
                ToastKind::Error,
            );
        }
    }
}
