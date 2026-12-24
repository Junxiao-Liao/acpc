use acpc_protocol::approvals::PermissionDecision;
use rust_i18n::t;
use uuid::Uuid;

use super::actions::{IdleActionContext, open_connect};
use super::session_bg_results::return_queued_prompts;
use crate::strings::app;
use crate::tui_app::background::{PendingOpKind, spawn_load_sessions};
use crate::tui_app::connect_actions::spawn_connect_current;
use crate::tui_app::history_actions::{
    busy_active, busy_toast, replace_with_disconnected_new, shutdown_replacement,
};
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::session_ops::{
    ForkSessionRequest, ResumeSessionRequest, spawn_fork_session, spawn_resume_session,
};
use crate::tui_app::state::ToastKind;
use crate::tui_app::tree_overlay::open_tree_overlay;

pub(super) async fn cancel_turn(ctx: &mut IdleActionContext<'_>) {
    if let (Some(active), Some(turn_id)) = (ctx.active.as_ref(), ctx.state.session.active_turn) {
        let _ = active.live.cancel(turn_id).await;
    }
}

pub(super) async fn submit_prompt(ctx: &mut IdleActionContext<'_>, text: String) {
    let IdleActionContext {
        store,
        local_cwd,
        bg_tx,
        sess_tx,
        state,
        ..
    } = ctx;
    if let Some(active) = ctx.active.as_ref() {
        if let Err(error) = active.live.submit(text.clone()).await {
            state.composer.editor.set_text(text);
            state.set_toast(
                t!(app::PROMPT_ERROR, error = error).into_owned(),
                ToastKind::Error,
            );
        }
    } else if state.pending_op_blocks_launch() {
        state.session.queued_launch_prompts.push(text);
        state.set_toast(t!(app::PROMPT_QUEUED).into_owned(), ToastKind::Info);
    } else if !spawn_connect_current(store, local_cwd, state, sess_tx, Some(text.clone())) {
        state.composer.editor.set_text(text);
        open_connect(store, bg_tx, state, false);
        state.set_toast(t!(app::CONNECT_HARNESS_FIRST).into_owned(), ToastKind::Info);
    }
}

pub(super) async fn resolve_permission(
    ctx: &mut IdleActionContext<'_>,
    id: Uuid,
    decision: PermissionDecision,
) {
    if let Some(active) = ctx.active.as_ref() {
        let _ = active.live.broker().resolve(id, decision).await;
    }
    if ctx.state.overlay.pending_permissions.len() <= 1
        && ctx.state.notifications.notice == t!(app::PERMISSION_APPROVAL_REQUIRED)
    {
        ctx.state.notifications.notice.clear();
    }
}

pub(super) fn open_sessions_overlay(ctx: &mut IdleActionContext<'_>) {
    let sessions = ctx.state.session.cached_sessions.clone();
    spawn_load_sessions(ctx.store.clone(), ctx.bg_tx.clone());
    ctx.state.overlay.overlay = Some(Overlay::Sessions {
        sessions,
        selected: 0,
        scroll: 0,
        query: Default::default(),
    });
}

pub(super) async fn resume_session(ctx: &mut IdleActionContext<'_>, id: Uuid) {
    if busy_active(ctx.active).await {
        busy_toast(ctx.state);
        return;
    }
    shutdown_replacement(ctx.active, ctx.bridge, ctx.state).await;
    return_queued_prompts(ctx.state);
    let (op_id, cancel) = ctx.state.start_pending_op(
        PendingOpKind::ResumingSession,
        t!(app::OP_RESUMING).into_owned(),
    );
    spawn_resume_session(
        ResumeSessionRequest {
            op_id,
            store: ctx.store.clone(),
            logical_session_id: id,
            model_override: None,
            orchestration: ctx.state.session.orchestration.clone(),
            initial_prompt: None,
        },
        cancel,
        ctx.sess_tx.clone(),
    );
}

pub(super) async fn start_new_session(ctx: &mut IdleActionContext<'_>) {
    if replace_with_disconnected_new(ctx.active, ctx.bridge, ctx.state).await
        && ctx.bridge_config.is_some()
    {
        spawn_connect_current(ctx.store, ctx.local_cwd, ctx.state, ctx.sess_tx, None);
    }
}

pub(super) async fn fork_session(ctx: &mut IdleActionContext<'_>, up_to_seq: Option<i64>) {
    let Some(source) = ctx.active.as_ref().map(|active| active.logical_session_id) else {
        ctx.state
            .set_toast(t!(app::CONNECT_BEFORE_FORK).into_owned(), ToastKind::Info);
        return;
    };
    if busy_active(ctx.active).await {
        busy_toast(ctx.state);
        return;
    }
    let cwd = ctx.state.session.local_cwd.clone();
    shutdown_replacement(ctx.active, ctx.bridge, ctx.state).await;
    let (op_id, cancel) = ctx.state.start_pending_op(
        PendingOpKind::ResumingSession,
        t!(app::OP_FORKING).into_owned(),
    );
    spawn_fork_session(
        ForkSessionRequest {
            op_id,
            store: ctx.store.clone(),
            source_session_id: source,
            up_to_seq,
            local_cwd: cwd,
            orchestration: ctx.state.session.orchestration.clone(),
            initial_prompt: None,
        },
        cancel,
        ctx.sess_tx.clone(),
    );
}

pub(super) async fn open_tree(ctx: &mut IdleActionContext<'_>) {
    if busy_active(ctx.active).await {
        busy_toast(ctx.state);
        return;
    }
    open_tree_overlay(ctx.active, ctx.store, ctx.state).await;
}

pub(super) async fn export_transcript(ctx: &mut IdleActionContext<'_>, path: Option<String>) {
    let IdleActionContext { state, store, .. } = ctx;
    let Some(live) = ctx.active.as_ref() else {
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
