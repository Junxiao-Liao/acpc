use acpc_core::LocalEventStore;
use acpc_core::local_events::branch::BranchPoint;
use acpc_protocol::approvals::PermissionDecision;
use acpc_protocol::capabilities::SessionControls;
use rust_i18n::t;
use uuid::Uuid;

use super::actions::{IdleActionContext, open_connect};
use crate::export_file::export_conversation;
use crate::strings::{app, commands};
use crate::tui_app::background::{BgResult, spawn_delete_session, spawn_load_sessions};
use crate::tui_app::connect_actions::spawn_connect_current;
use crate::tui_app::history_actions::{
    leave_session, may_leave, replace_with_disconnected_new, with_stopped_task,
};
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::session_ops::{
    ResumeFolder, STOPPING_IS_AWAITED_FOR, spawn_branch_session, spawn_load_branch_page,
    spawn_resume_session,
};
use crate::tui_app::state::session::NextSession;
use crate::tui_app::state::{ToastKind, TuiState};
use crate::tui_app::stored_conversation::stored_conversation;
use crate::tui_app::submitted_prompt::SubmittedPrompt;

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
        state.hold_prompt(prompt);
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
        state.hold_prompt(prompt);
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

pub(super) fn delete_session(ctx: &mut IdleActionContext<'_>, id: Uuid) {
    let is_active = ctx.state.session.logical_session_id == Some(id)
        || ctx
            .active
            .as_ref()
            .is_some_and(|active| active.logical_session_id == id);
    if !is_active {
        spawn_delete_session(ctx.store.clone(), id, ctx.bg_tx.clone());
        return;
    }
    ctx.state.cancel_launch();
    ctx.state.return_queued_prompts();
    if let Some(old_bridge) = ctx.bridge.take() {
        old_bridge.cancel.cancel();
    }
    let left = ctx.active.take();
    ctx.state.session.mode_change = None;
    ctx.state.return_waiting_prompts();
    let store = ctx.store.clone();
    let tx = ctx.bg_tx.clone();
    tokio::spawn(async move {
        if let Some(left) = left {
            let stopping = tokio::spawn(async move { left.live.stop().await });
            let _ = tokio::time::timeout(STOPPING_IS_AWAITED_FOR, stopping).await;
        }
        let error = store
            .delete_session(id)
            .await
            .err()
            .map(|error| error.to_string());
        let _ = tx.send(BgResult::SessionDeleted { id, error });
    });
}

pub(super) async fn resume_session(ctx: &mut IdleActionContext<'_>, id: Uuid) {
    if ctx.state.open_session_id() == Some(id) {
        ctx.state.overlay.overlay = None;
        return;
    }
    if !may_leave(ctx.active.as_ref(), ctx.state, NextSession::Saved(id)).await {
        return;
    }
    ctx.state.overlay.overlay = None;
    ctx.state.return_queued_prompts();
    let op = ctx
        .state
        .start_launch(None, t!(app::OP_RESUMING), ctx.store, ctx.sess_tx);
    let folder = ResumeFolder::SavedOr(ctx.local_cwd.to_path_buf());
    spawn_resume_session(op, id, None, None, folder);
}

pub(super) async fn start_new_session(ctx: &mut IdleActionContext<'_>) {
    if !may_leave(ctx.active.as_ref(), ctx.state, NextSession::New).await {
        keep_command(ctx.state, "/new");
        return;
    }
    ctx.state.overlay.overlay = None;
    replace_with_disconnected_new(ctx.active, ctx.bridge, ctx.store, ctx.state).await;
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

pub(super) async fn fork_session(ctx: &mut IdleActionContext<'_>) {
    let Some(shown) = ctx.state.session.stored_conversation() else {
        ctx.state
            .set_toast(t!(app::NOTHING_TO_FORK).into_owned(), ToastKind::Info);
        return;
    };
    if !may_leave(ctx.active.as_ref(), ctx.state, NextSession::Fork).await {
        keep_command(ctx.state, "/fork");
        return;
    }
    let turn_is_running = ctx.state.session.active_turn.is_some();
    let point = match end_of_finished_turns(ctx.store, shown, turn_is_running).await {
        Ok(point) => point,
        Err(error) => {
            ctx.state.set_toast(
                t!(app::HISTORY_LOAD_FAILED, error = error).into_owned(),
                ToastKind::Error,
            );
            return;
        }
    };
    ctx.state.overlay.overlay = None;
    let harness = ctx.state.session.harness.clone();
    let folder = ctx.state.session.local_cwd.clone();
    let op = ctx
        .state
        .start_launch(None, t!(app::OP_FORKING), ctx.store, ctx.sess_tx);
    spawn_branch_session(op, Uuid::new_v4(), point, harness, folder);
}

async fn end_of_finished_turns(
    store: &LocalEventStore,
    shown: BranchPoint,
    turn_is_running: bool,
) -> anyhow::Result<BranchPoint> {
    let finished = if turn_is_running {
        let running = store.latest_turn_start(shown.session).await?;
        running.map_or(0, |running| running - 1)
    } else {
        store.head(shown.session).await?
    };
    Ok(BranchPoint {
        up_to_seq: shown.up_to_seq.min(finished),
        ..shown
    })
}

pub(super) async fn continue_from(
    ctx: &mut IdleActionContext<'_>,
    point: BranchPoint,
    draft: Option<String>,
) {
    let next = NextSession::Branch(point);
    if !may_leave(ctx.active.as_ref(), ctx.state, next).await {
        return;
    }
    let state = &mut *ctx.state;
    state.overlay.overlay = None;
    state.cancel_launch();
    state.return_queued_prompts();
    let stopped = leave_session(ctx.active, ctx.bridge, ctx.store, state).await;
    let branch = Uuid::new_v4();
    let harness = state.session.harness.clone();
    state.reset_for_session(branch, harness, SessionControls::default());
    state.session.branch_point = Some(point);
    if let Some(draft) = draft {
        state.composer.editor.insert_before_draft(&draft);
    }
    spawn_load_branch_page(ctx.store.clone(), point, branch, ctx.sess_tx.clone());
    let notice = with_stopped_task(t!(app::CONTINUES_IN_A_BRANCH).into_owned(), stopped);
    state.set_toast(notice, ToastKind::Info);
}

pub(super) fn export_transcript(ctx: &mut IdleActionContext<'_>, path: String) {
    let Some(conversation) = ctx.state.session.stored_conversation() else {
        ctx.state
            .set_toast(t!(app::NOTHING_TO_EXPORT).into_owned(), ToastKind::Info);
        return;
    };
    let folder = ctx.state.session.local_cwd.clone();
    let (store, results) = (ctx.store.clone(), ctx.bg_tx.clone());
    tokio::spawn(async move {
        let exported = export_conversation(&store, conversation, &folder, &path).await;
        let exported = exported.map_err(|error| format!("{error:#}"));
        let _ = results.send(BgResult::Exported(exported));
    });
}

pub(super) fn copy_whole_conversation(ctx: &mut IdleActionContext<'_>) {
    let Some(shown) = ctx.state.session.stored_conversation() else {
        return ctx
            .state
            .set_toast(t!(commands::NOTHING_TO_COPY), ToastKind::Info);
    };
    let (store, results) = (ctx.store.clone(), ctx.bg_tx.clone());
    tokio::spawn(async move {
        let conversation = stored_conversation(&store, shown).await;
        let conversation = conversation.map_err(|error| error.to_string());
        let _ = results.send(BgResult::ConversationToCopy(conversation));
    });
}
