use acpc_protocol::approvals::PermissionDecision;
use rust_i18n::t;
use uuid::Uuid;

use super::actions::{IdleActionContext, open_connect};
use crate::export_file::export_conversation;
use crate::strings::{app, commands};
use crate::tui_app::background::{PendingOpKind, spawn_load_sessions};
use crate::tui_app::clipboard::copy_conversation;
use crate::tui_app::connect_actions::spawn_connect_current;
use crate::tui_app::history_actions::{may_leave, replace_with_disconnected_new};
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::session_ops::ResumeFolder;
use crate::tui_app::session_ops::{spawn_fork_session, spawn_resume_session};
use crate::tui_app::state::session::NextSession;
use crate::tui_app::state::{ToastKind, TuiState};
use crate::tui_app::stored_conversation::stored_conversation;
use crate::tui_app::submitted_prompt::SubmittedPrompt;
use crate::tui_app::tree_overlay::open_tree_overlay;

pub(super) async fn cancel_turn(ctx: &mut IdleActionContext<'_>) {
    if let (Some(active), Some(turn_id)) = (ctx.active.as_ref(), ctx.state.session.active_turn) {
        ctx.state.session.cancelling_turn |= active.live.cancel(turn_id).await.is_ok();
    }
}

pub(super) async fn submit_prompt(ctx: &mut IdleActionContext<'_>, prompt: SubmittedPrompt) {
    let IdleActionContext {
        store,
        local_cwd,
        bg_tx,
        sess_tx,
        state,
        ..
    } = ctx;
    if state.pending_op_holds_prompts() {
        state.session.queued_launch_prompts.push(prompt);
        state.set_toast(t!(app::PROMPT_QUEUED).into_owned(), ToastKind::Info);
    } else if let Some(active) = ctx.active.as_ref() {
        let submitted = prompt
            .clone()
            .submit(&active.live, store, active.logical_session_id);
        if let Err(error) = submitted.await {
            state.composer.editor.set_text(prompt.into_text());
            state.set_toast(
                t!(app::PROMPT_ERROR, error = error).into_owned(),
                ToastKind::Error,
            );
        }
    } else if spawn_connect_current(store, local_cwd, state, sess_tx) {
        state.session.queued_launch_prompts.push(prompt);
    } else {
        state.composer.editor.set_text(prompt.into_text());
        open_connect(store, bg_tx, state, false);
        state.set_toast(t!(app::PLACEHOLDER_CONNECT).into_owned(), ToastKind::Info);
    }
}

pub(super) async fn resolve_permission(
    ctx: &mut IdleActionContext<'_>,
    id: Uuid,
    decision: PermissionDecision,
) {
    if let Some(active) = ctx.active.as_ref()
        && let Err(error) = active.live.broker().resolve(id, decision).await
    {
        ctx.state.set_toast(
            t!(app::DECISION_NOT_SENT, error = error).into_owned(),
            ToastKind::Error,
        );
    }
}

pub(super) fn open_sessions_overlay(ctx: &mut IdleActionContext<'_>) {
    let sessions = ctx.state.session.cached_sessions.clone();
    spawn_load_sessions(ctx.store.clone(), ctx.bg_tx.clone());
    ctx.state.overlay.overlay = Some(Overlay::sessions(sessions, ctx.state.open_session_id()));
}

pub(super) async fn resume_session(ctx: &mut IdleActionContext<'_>, id: Uuid) {
    if ctx
        .active
        .as_ref()
        .is_some_and(|active| active.logical_session_id == id)
    {
        ctx.state.overlay.overlay = None;
        return;
    }
    if !may_leave(ctx.active.as_ref(), ctx.state, NextSession::Saved(id)).await {
        return;
    }
    ctx.state.overlay.overlay = None;
    ctx.state.return_queued_prompts();
    let op = ctx.state.start_launch(
        PendingOpKind::ResumingSession,
        t!(app::OP_RESUMING),
        ctx.store,
        ctx.sess_tx,
    );
    let folder = ResumeFolder::SavedOr(ctx.local_cwd.to_path_buf());
    spawn_resume_session(op, id, None, None, folder);
}

pub(super) async fn start_new_session(ctx: &mut IdleActionContext<'_>) {
    if !may_leave(ctx.active.as_ref(), ctx.state, NextSession::New).await {
        keep_command(ctx.state, "/new");
        return;
    }
    ctx.state.overlay.overlay = None;
    replace_with_disconnected_new(ctx.active, ctx.bridge, ctx.state).await;
    if ctx.bridge_config.is_some() {
        spawn_connect_current(ctx.store, ctx.local_cwd, ctx.state, ctx.sess_tx);
    }
}

fn keep_command(state: &mut TuiState, command: &str) {
    if state.overlay.overlay.is_none() && state.composer.editor.is_empty() {
        state.composer.editor.set_text(command.to_owned());
        state.composer.slash_popup_dismissed = Some(command.to_owned());
    }
}

pub(super) async fn fork_session(ctx: &mut IdleActionContext<'_>, up_to_seq: Option<i64>) {
    let Some(source) = ctx.state.session.logical_session_id else {
        ctx.state
            .set_toast(t!(app::NOTHING_TO_FORK).into_owned(), ToastKind::Info);
        return;
    };
    let next = NextSession::Fork(up_to_seq);
    if !may_leave(ctx.active.as_ref(), ctx.state, next).await {
        keep_command(ctx.state, "/fork");
        return;
    }
    ctx.state.overlay.overlay = None;
    let turn_is_running = ctx.state.session.active_turn.is_some();
    let cwd = ctx.state.session.local_cwd.clone();
    let op = ctx.state.start_launch(
        PendingOpKind::ResumingSession,
        t!(app::OP_FORKING),
        ctx.store,
        ctx.sess_tx,
    );
    spawn_fork_session(op, source, up_to_seq, turn_is_running, cwd);
}

pub(super) async fn open_tree(ctx: &mut IdleActionContext<'_>) {
    open_tree_overlay(ctx.store, ctx.state).await;
}

pub(super) async fn export_transcript(ctx: &mut IdleActionContext<'_>, path: String) {
    let IdleActionContext { state, store, .. } = ctx;
    let Some(id) = state.session.logical_session_id else {
        state.set_toast(t!(app::NOTHING_TO_EXPORT).into_owned(), ToastKind::Info);
        return;
    };
    match export_conversation(store, id, &state.session.local_cwd, &path).await {
        Ok(path) => state.set_toast(
            t!(app::EXPORTED_TOAST, path = path.display()).into_owned(),
            ToastKind::Success,
        ),
        Err(error) => state.set_toast(
            t!(app::EXPORT_FAILED, error = format!("{error:#}")).into_owned(),
            ToastKind::Error,
        ),
    }
}

pub(super) async fn copy_whole_conversation(ctx: &mut IdleActionContext<'_>) {
    let IdleActionContext { state, store, .. } = ctx;
    let stored = match state.session.logical_session_id {
        Some(id) => stored_conversation(store, id).await.map(Some),
        None => Ok(None),
    };
    match stored {
        Ok(Some(conversation)) if conversation.turns > 0 => copy_conversation(state, &conversation),
        Ok(_) => state.set_toast(t!(commands::NOTHING_TO_COPY), ToastKind::Info),
        Err(error) => state.set_toast(
            t!(app::HISTORY_LOAD_FAILED, error = error).into_owned(),
            ToastKind::Error,
        ),
    }
}
