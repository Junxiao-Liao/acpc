use std::path::Path;

use acpc_core::LocalEventStore;
use tokio::sync::mpsc;

use rust_i18n::t;

use super::bg_results_setup::show_setup_status;
use super::harness_actions::keep_as_default;
use crate::remote_bridge::LiveBridge;
use crate::strings::{app, bridge};
use crate::tui_app::background::{BgResult, spawn_reload_setup};
use crate::tui_app::bridge::open_bridge;
use crate::tui_app::connect_state::ConnectScreen;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::session_ops::{
    ActiveSession, LaunchEnd, LaunchFailure, SessionBgResult, StartedOutcome, finalize_active,
};
use crate::tui_app::state::{ToastKind, TuiState};
use crate::tui_app::submitted_prompt::SubmittedPrompt;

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
        SessionBgResult::Launch {
            op_id,
            end,
            initial_prompt,
        } => {
            let current = ctx.state.finish_pending_op(op_id);
            match end {
                LaunchEnd::Started(launched, notice) if current => {
                    Box::pin(adopt_launched_session(
                        &mut ctx,
                        *launched,
                        notice,
                        initial_prompt,
                    ))
                    .await;
                }
                LaunchEnd::Started(launched, _) => {
                    discard_launched_session(ctx.state, *launched, initial_prompt).await;
                }
                LaunchEnd::Failed(failure) => {
                    report_launch_failure(&mut ctx, &failure, initial_prompt);
                }
                LaunchEnd::Cancelled => return_launch_prompts(ctx.state, initial_prompt),
            }
        }
        SessionBgResult::Switched {
            op_id,
            target,
            becomes_default,
            outcome,
        } => {
            ctx.state.finish_pending_op(op_id);
            match outcome {
                Ok(()) => {
                    if becomes_default {
                        keep_as_default(ctx.store, ctx.state, &target);
                    }
                    apply_switched_harness(&mut ctx, &target).await;
                }
                Err(error) => {
                    ctx.state.return_queued_prompts();
                    show_setup_status(
                        ctx.state,
                        t!(app::SWITCH_FAILED, error = error).into_owned(),
                        ToastKind::Error,
                    );
                }
            }
        }
    }
}

fn return_launch_prompts(state: &mut TuiState, initial_prompt: Option<SubmittedPrompt>) {
    let queued = if state.pending_op_blocks_launch() {
        Vec::new()
    } else {
        std::mem::take(&mut state.session.queued_launch_prompts)
    };
    state.return_prompts_to_composer(initial_prompt.into_iter().chain(queued));
}

async fn discard_launched_session(
    state: &mut TuiState,
    launched: StartedOutcome,
    initial_prompt: Option<SubmittedPrompt>,
) {
    launched.launched.session.shutdown().await;
    return_launch_prompts(state, initial_prompt);
}

async fn adopt_launched_session(
    ctx: &mut SessionBgContext<'_>,
    launched: StartedOutcome,
    notice: String,
    initial_prompt: Option<SubmittedPrompt>,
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
    }
    if let Some(old) = ctx.active.take() {
        old.shutdown().await;
    }
    let started = finalize_active(launched, ctx.store, ctx.state).await;
    let has_prompt =
        initial_prompt.is_some() || !ctx.state.session.queued_launch_prompts.is_empty();
    submit_waiting_prompts(&started, ctx.store, ctx.state, initial_prompt).await;
    attach_configured_bridge(ctx, &started).await;
    *ctx.active = Some(started);
    ctx.state.overlay.overlay = None;
    if !has_prompt {
        ctx.state.set_toast(notice, ToastKind::Success);
    }
}

pub(crate) async fn release_held_prompts(
    active: Option<&ActiveSession>,
    store: &LocalEventStore,
    state: &mut TuiState,
) {
    match active {
        Some(active) => submit_waiting_prompts(active, store, state, None).await,
        None => state.return_queued_prompts(),
    }
}

async fn submit_waiting_prompts(
    started: &ActiveSession,
    store: &LocalEventStore,
    state: &mut TuiState,
    initial_prompt: Option<SubmittedPrompt>,
) {
    let queued = std::mem::take(&mut state.session.queued_launch_prompts);
    let mut waiting = initial_prompt.into_iter().chain(queued);
    while let Some(prompt) = waiting.next() {
        let submitted = prompt
            .clone()
            .submit(&started.live, store, started.logical_session_id);
        if let Err(error) = submitted.await {
            state.return_prompts_to_composer(std::iter::once(prompt).chain(waiting));
            state.set_toast(
                t!(app::PROMPT_ERROR, error = error).into_owned(),
                ToastKind::Error,
            );
            return;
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
        Ok(opened) => *ctx.bridge = Some(opened),
        Err(error) => ctx.state.set_toast(
            t!(bridge::ATTACH_FAILED, error = error).into_owned(),
            ToastKind::Error,
        ),
    }
}

fn report_launch_failure(
    ctx: &mut SessionBgContext<'_>,
    failure: &LaunchFailure,
    initial_prompt: Option<SubmittedPrompt>,
) {
    return_launch_prompts(ctx.state, initial_prompt);
    let failed = t!(app::LAUNCH_FAILED, error = failure.message);
    let message = if failure.login_required {
        format!("{failed}\n{}", t!(app::LOGIN_FROM_CONNECT))
    } else {
        failed.into_owned()
    };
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

async fn apply_switched_harness(ctx: &mut SessionBgContext<'_>, target: &str) {
    if let Some(live) = ctx.active.as_ref() {
        ctx.state.session.controls = live.live.controls().await;
        if let Some(mode) = live.live.active_mode().await {
            ctx.state.session.enter_mode(mode);
        }
    }
    ctx.state.session.harness = target.to_owned();
    ctx.state.clear_worker_tree();
    show_setup_status(
        ctx.state,
        t!(app::SWITCHED_TO, target = target).into_owned(),
        ToastKind::Success,
    );
}
