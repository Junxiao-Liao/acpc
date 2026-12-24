use std::path::Path;

use acpc_core::LocalEventStore;
use tokio::sync::mpsc;

use rust_i18n::t;

use crate::remote_bridge::LiveBridge;
use crate::strings::{app, bridge};
use crate::tui_app::background::{BgResult, spawn_reload_setup};
use crate::tui_app::bridge::open_bridge;
use crate::tui_app::connect_state::ConnectScreen;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::session_ops::{
    ActiveSession, SessionBgResult, StartedOutcome, finalize_active,
};
use crate::tui_app::state::{ToastKind, TuiState};

pub(crate) struct SessionBgContext<'a> {
    pub active: &'a mut Option<ActiveSession>,
    pub bridge: &'a mut Option<LiveBridge>,
    pub bridge_config: &'a Option<(String, String)>,
    pub store: &'a LocalEventStore,
    pub local_cwd: &'a Path,
    pub bg_tx: &'a mpsc::UnboundedSender<BgResult>,
    pub state: &'a mut TuiState,
}

pub(crate) async fn apply_session_bg_result(
    result: SessionBgResult,
    mut ctx: SessionBgContext<'_>,
) {
    match result {
        SessionBgResult::Started {
            op_id,
            outcome,
            notice,
            initial_prompt,
        } => {
            let current = ctx.state.finish_pending_op(op_id);
            match outcome {
                Ok(launched) if current => {
                    Box::pin(adopt_launched_session(
                        &mut ctx,
                        *launched,
                        notice,
                        initial_prompt,
                    ))
                    .await;
                }
                Ok(launched) => {
                    discard_launched_session(ctx.state, *launched, initial_prompt).await;
                }
                Err(error) => report_launch_failure(&mut ctx, &error, initial_prompt),
            }
        }
        SessionBgResult::Switched {
            op_id,
            target,
            outcome,
            post_model_outcome,
        } => {
            ctx.state.finish_pending_op(op_id);
            match outcome {
                Ok(()) => {
                    apply_switched_harness(&mut ctx, &target, post_model_outcome).await;
                }
                Err(error) => ctx.state.set_toast(
                    t!(app::SWITCH_FAILED, error = error).into_owned(),
                    ToastKind::Error,
                ),
            }
        }
    }
}

fn restore_initial_prompt(state: &mut TuiState, initial_prompt: Option<String>) {
    if let Some(text) = initial_prompt {
        state.composer.editor.set_text(text);
    }
}

async fn discard_launched_session(
    state: &mut TuiState,
    launched: StartedOutcome,
    initial_prompt: Option<String>,
) {
    launched.launched.session.shutdown().await;
    restore_initial_prompt(state, initial_prompt);
}

async fn adopt_launched_session(
    ctx: &mut SessionBgContext<'_>,
    launched: StartedOutcome,
    notice: String,
    initial_prompt: Option<String>,
) {
    if let Some(old) = ctx.active.as_ref()
        && !old.live.is_idle().await
    {
        discard_launched_session(ctx.state, launched, initial_prompt).await;
        ctx.state
            .set_toast(t!(app::LAUNCH_DISCARDED).into_owned(), ToastKind::Error);
        return;
    }
    if let Some(old_bridge) = ctx.bridge.take() {
        old_bridge.cancel.cancel();
        ctx.state.notifications.bridge_active = false;
    }
    if let Some(old) = ctx.active.take() {
        old.shutdown().await;
    }
    let started = finalize_active(launched, ctx.store, ctx.state).await;
    submit_waiting_prompts(&started, ctx.state, initial_prompt).await;
    attach_configured_bridge(ctx, &started).await;
    *ctx.active = Some(started);
    ctx.state.overlay.overlay = None;
    ctx.state.set_toast(notice, ToastKind::Success);
}

async fn submit_waiting_prompts(
    started: &ActiveSession,
    state: &mut TuiState,
    initial_prompt: Option<String>,
) {
    if let Some(text) = initial_prompt
        && let Err(error) = started.live.submit(text.clone()).await
    {
        state.composer.editor.set_text(text);
        state.set_toast(
            t!(app::PROMPT_ERROR, error = error).into_owned(),
            ToastKind::Error,
        );
    }
    let queued = std::mem::take(&mut state.session.queued_launch_prompts);
    for text in queued {
        if let Err(error) = started.live.submit(text.clone()).await {
            state.session.queued_launch_prompts.push(text);
            state.set_toast(
                t!(app::QUEUED_PROMPT_ERROR, error = error).into_owned(),
                ToastKind::Error,
            );
            break;
        }
    }
}

async fn attach_configured_bridge(ctx: &mut SessionBgContext<'_>, started: &ActiveSession) {
    let Some((host, token)) = ctx.bridge_config.clone() else {
        return;
    };
    let opened = Box::pin(open_bridge(
        started,
        ctx.store,
        ctx.local_cwd,
        &ctx.state.session.harness,
        host,
        token,
    ))
    .await;
    match opened {
        Ok(opened) => {
            ctx.state.notifications.bridge_active = true;
            *ctx.bridge = Some(opened);
        }
        Err(error) => ctx.state.set_toast(
            t!(bridge::ATTACH_FAILED, error = error).into_owned(),
            ToastKind::Error,
        ),
    }
}

fn report_launch_failure(
    ctx: &mut SessionBgContext<'_>,
    error: &str,
    initial_prompt: Option<String>,
) {
    restore_initial_prompt(ctx.state, initial_prompt);
    let message = t!(app::LAUNCH_FAILED, error = error).into_owned();
    ctx.state.set_toast(message.clone(), ToastKind::Error);
    if ctx.active.is_none() && ctx.state.session.harness.is_empty() {
        let snapshot = ctx.state.session.cached_setup.clone().unwrap_or_default();
        let mut connect = ConnectScreen::from_snapshot(snapshot, false);
        connect.loading = true;
        connect.status = message;
        connect.status_is_error = true;
        ctx.state.overlay.overlay = Some(Overlay::Connect(Box::new(connect)));
        spawn_reload_setup(None, ctx.store.clone(), ctx.bg_tx.clone());
    }
}

async fn apply_switched_harness(
    ctx: &mut SessionBgContext<'_>,
    target: &str,
    post_model_outcome: Option<Result<(), String>>,
) {
    if let Some(live) = ctx.active.as_ref() {
        ctx.state.session.controls = live.live.controls().await;
        if let Some(mode) = live.live.active_mode().await {
            ctx.state.session.approval_mode = mode;
        }
    }
    ctx.state.session.harness = target.to_owned();
    ctx.state.streaming.workers.clear();
    if let Some(Err(error)) = post_model_outcome {
        ctx.state.set_toast(
            t!(app::SWITCHED_MODEL_FAILED, target = target, error = error).into_owned(),
            ToastKind::Error,
        );
    } else {
        ctx.state.set_toast(
            t!(app::SWITCHED_TO, target = target).into_owned(),
            ToastKind::Success,
        );
    }
}
