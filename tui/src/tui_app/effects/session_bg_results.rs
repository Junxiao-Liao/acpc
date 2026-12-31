use std::path::Path;

use acpc_core::{LocalEventStore, SettingChange};
use acpc_protocol::capabilities::SessionControls;
use tokio::sync::mpsc;
use uuid::Uuid;

use rust_i18n::t;

use super::bg_results_setup::show_setup_status;
use super::harness_actions::keep_as_default;
use crate::remote_bridge::LiveBridge;
use crate::strings::{app, boards, bridge};
use crate::tui_app::background::{BgResult, spawn_reload_setup};
use crate::tui_app::board_actions::spawn_load_boards;
use crate::tui_app::board_state::{StoredBoard, add_stored_boards};
use crate::tui_app::bridge::open_bridge;
use crate::tui_app::bridge_actions::EnableBridgeContext;
use crate::tui_app::composer_commands::unknown_command_message;
use crate::tui_app::history_actions::{leave_session, show_older_history, with_stopped_task};
use crate::tui_app::overlay_state::{Overlay, SetupOverlay, SetupTab};
use crate::tui_app::session_ops::mode_change::show_mode_outcome;
use crate::tui_app::session_ops::{
    ActiveSession, LaunchEnd, LaunchFailure, LoadedPage, SavedConversation, SessionBgResult,
    StartedOutcome, finalize_active, show_history, stop_in_background,
};
use crate::tui_app::side_question::show_side_answer;
use crate::tui_app::sign_in_actions::finish_sign_in;
use crate::tui_app::state::state_events::turn_failure_message;
use crate::tui_app::state::{RenderMetrics, ToastKind, TuiState};
use crate::tui_app::submitted_prompt::join_messages;

pub(crate) struct SessionBgContext<'a> {
    pub active: &'a mut Option<ActiveSession>,
    pub bridge: &'a mut Option<LiveBridge>,
    pub bridge_config: &'a mut Option<(String, String)>,
    pub store: &'a LocalEventStore,
    pub local_cwd: &'a Path,
    pub bg_tx: &'a mpsc::UnboundedSender<BgResult>,
    pub sess_tx: &'a mpsc::UnboundedSender<SessionBgResult>,
    pub state: &'a mut TuiState,
    pub metrics: &'a RenderMetrics,
}

pub(crate) async fn apply_session_bg_result(
    result: SessionBgResult,
    mut ctx: SessionBgContext<'_>,
) {
    match result {
        SessionBgResult::SavedConversation {
            op_id,
            conversation,
        } => {
            if ctx.active.is_none() && ctx.state.is_starting(op_id) {
                let id = conversation.id;
                show_saved_conversation(ctx.state, *conversation);
                spawn_load_boards(ctx.store.clone(), id, ctx.sess_tx.clone());
            }
        }
        SessionBgResult::DriverStopped { session, error } => {
            show_end_of_stopped_session(&mut ctx, session, &error).await;
        }
        SessionBgResult::ModeChanged { session, outcome } => {
            let active = ctx.active.as_ref();
            let active = active.filter(|active| active.logical_session_id == session);
            if let Some(active) = active
                && ctx.state.session.mode_change.is_some()
            {
                show_mode_outcome(active, ctx.store, ctx.state, *outcome, ctx.sess_tx);
            }
        }
        SessionBgResult::OlderHistory { session, page } => {
            show_older_history(ctx.state, ctx.metrics, session, page);
        }
        SessionBgResult::Boards { session, boards } => show_boards(ctx.state, session, boards),
        SessionBgResult::BranchPage { branch, page } => show_branch(ctx.state, branch, page),
        SessionBgResult::Launch { op_id, end } => {
            let current = ctx.state.finish_pending_op(op_id);
            match end {
                LaunchEnd::Started(launched, notice) if current => {
                    Box::pin(adopt_launched_session(&mut ctx, *launched, notice)).await;
                }
                LaunchEnd::Started(launched, _) => discard_launched_session(&mut ctx, *launched),
                LaunchEnd::Failed(failure) => {
                    report_launch_failure(&mut ctx, &failure);
                }
                LaunchEnd::Cancelled => ctx.state.return_prompts_no_longer_held(),
            }
        }
        SessionBgResult::SideAnswer { id, progress } => {
            show_side_answer(ctx.state, id, progress);
        }
        SessionBgResult::BridgeSignedIn {
            id,
            origin,
            outcome,
        } => {
            let bridge_context = EnableBridgeContext {
                active: ctx.active,
                store: ctx.store,
                local_cwd: ctx.local_cwd,
                bridge: ctx.bridge,
                bridge_config: ctx.bridge_config,
                sess_tx: ctx.sess_tx,
                state: ctx.state,
            };
            finish_sign_in(id, origin, outcome, bridge_context).await;
        }
        SessionBgResult::Switched {
            op_id,
            target,
            becomes_default,
            outcome,
        } => {
            ctx.state.finish_pending_op(op_id);
            match outcome {
                Ok(change) => {
                    if becomes_default {
                        keep_as_default(ctx.store, ctx.state, &target).await;
                    }
                    match change {
                        SettingChange::InEffect => apply_switched_harness(&mut ctx, &target).await,
                        SettingChange::AfterThisTurn => show_setup_status(
                            ctx.state,
                            t!(app::SWITCHES_NEXT_TURN, target = target).into_owned(),
                            ToastKind::Success,
                        ),
                    }
                }
                Err(error) => {
                    ctx.state.return_prompts_no_longer_held();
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

async fn show_end_of_stopped_session(ctx: &mut SessionBgContext<'_>, session: Uuid, error: &str) {
    if ctx.state.session.logical_session_id != Some(session) {
        return;
    }
    while let Ok(events) = ctx.store.replay(session, ctx.state.session.last_seq).await
        && !events.is_empty()
    {
        ctx.state.apply_new_events(&events);
    }
    if !ctx.state.last_row_says(&turn_failure_message(Some(error))) {
        ctx.state
            .show_lasting_error(&t!(app::SESSION_STOPPED, error = error));
    }
}

fn show_saved_conversation(state: &mut TuiState, conversation: SavedConversation) {
    let SavedConversation {
        id,
        harness,
        folder,
        history,
    } = conversation;
    state.name_starting_harness(&harness);
    if !state.shows_conversation(id) {
        state.reset_for_session(id, harness, SessionControls::default());
        show_history(state, folder, history);
    }
}

fn show_boards(state: &mut TuiState, session: Uuid, boards: Result<Vec<StoredBoard>, String>) {
    if state.session.logical_session_id != Some(session) {
        return;
    }
    match boards {
        Ok(boards) => add_stored_boards(state, boards),
        Err(error) => state.set_toast(t!(boards::LOAD_FAILED, error = error), ToastKind::Error),
    }
}

fn show_branch(state: &mut TuiState, branch: Uuid, page: LoadedPage) {
    let is_expected = state.session.branch_point.is_some()
        && state.session.logical_session_id == Some(branch)
        && state.session.last_seq == 0;
    if is_expected {
        let folder = state.session.local_cwd.clone();
        show_history(state, folder, page);
    }
}

fn discard_launched_session(ctx: &mut SessionBgContext<'_>, outcome: StartedOutcome) {
    let launched = outcome.launched;
    let store = ctx.store.clone();
    stop_in_background(ctx.state, async move {
        launched.session.shutdown().await;
        if launched.is_new {
            let _ = store.delete_session(launched.logical_session_id).await;
        }
    });
    ctx.state.return_prompts_no_longer_held();
}

async fn adopt_launched_session(
    ctx: &mut SessionBgContext<'_>,
    launched: StartedOutcome,
    notice: String,
) {
    let stopped = leave_session(ctx.active, ctx.bridge, ctx.store, ctx.state).await;
    let was_shown = ctx
        .state
        .shows_conversation(launched.launched.logical_session_id);
    let only_for_commands = ctx.state.session.started_for_commands;
    let shown_before = ctx.state.streaming.transcript.clone();
    let mut started = finalize_active(launched, ctx.store, ctx.state).await;
    if only_for_commands && ctx.state.streaming.transcript.is_empty() {
        ctx.state.streaming.transcript = shown_before;
        ctx.state.bump_transcript();
    }
    started.is_kept_without_prompts |= ctx.bridge_config.is_some();
    let has_prompt = !ctx.state.session.queued_launch_prompts.is_empty();
    spawn_load_boards(
        ctx.store.clone(),
        started.logical_session_id,
        ctx.sess_tx.clone(),
    );
    submit_waiting_prompts(&started, ctx.store, ctx.state).await;
    attach_configured_bridge(ctx, &started).await;
    *ctx.active = Some(started);
    if !was_shown {
        ctx.state.overlay.close_screens_of_old_session();
    }
    let says_something_else = was_shown && ctx.state.notifications.toast.is_some();
    if stopped.is_some() || !(has_prompt || says_something_else || only_for_commands) {
        let notice = with_stopped_task(notice, stopped);
        ctx.state.set_toast(notice, ToastKind::Success);
    }
}

pub(crate) async fn release_held_prompts(
    active: Option<&ActiveSession>,
    store: &LocalEventStore,
    state: &mut TuiState,
) {
    match active {
        Some(active) => submit_waiting_prompts(active, store, state).await,
        None => state.return_queued_prompts(),
    }
}

async fn submit_waiting_prompts(
    started: &ActiveSession,
    store: &LocalEventStore,
    state: &mut TuiState,
) {
    if state.session.awaits_commands_of_harness() {
        return;
    }
    let queued = std::mem::take(&mut state.session.queued_launch_prompts);
    let mut waiting = join_messages(queued).into_iter();
    while let Some(prompt) = waiting.next() {
        let refusal = if prompt.is_unknown_to(&state.session.controls) {
            let message = unknown_command_message(prompt.text(), &state.session.harness);
            Some((message, ToastKind::RefusedInput))
        } else {
            let submitted = prompt
                .clone()
                .submit(&started.live, store, started.logical_session_id);
            let failure = |error| {
                (
                    t!(app::PROMPT_ERROR, error = error).into_owned(),
                    ToastKind::Error,
                )
            };
            submitted.await.err().map(failure)
        };
        if let Some((message, kind)) = refusal {
            state.return_prompts_to_composer(std::iter::once(prompt).chain(waiting));
            state.set_toast(message, kind);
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
            t!(bridge::CONNECT_FAILED, error = error).into_owned(),
            ToastKind::Error,
        ),
    }
}

fn report_launch_failure(ctx: &mut SessionBgContext<'_>, failure: &LaunchFailure) {
    ctx.state.return_prompts_no_longer_held();
    let failed = t!(app::LAUNCH_FAILED, error = failure.message);
    let message = if failure.login_required {
        format!("{failed}\n{}", t!(app::LOGIN_FROM_CONNECT))
    } else {
        failed.into_owned()
    };
    ctx.state.set_toast(message.clone(), ToastKind::Error);
    if ctx.active.is_none() && ctx.state.session.harness.is_empty() {
        let snapshot = ctx.state.session.cached_setup.clone().unwrap_or_default();
        let mut setup = SetupOverlay::from_snapshot(
            SetupTab::Harnesses,
            snapshot,
            &ctx.state.session.harness,
            false,
            None,
        );
        setup.connect.status = message;
        setup.connect.status_is_error = true;
        ctx.state.overlay.overlay = Some(Overlay::Setup(Box::new(setup)));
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
    target.clone_into(&mut ctx.state.session.harness);
    show_setup_status(
        ctx.state,
        t!(app::SWITCHED_TO, target = target).into_owned(),
        ToastKind::Success,
    );
}
