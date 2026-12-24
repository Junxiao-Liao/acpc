mod actions;
mod background;
mod background_fusion;
mod bg_results;
mod bg_results_harness;
mod bridge;
mod bridge_actions;
mod clipboard;
mod command_line;
mod commands;
mod composer_commands;
mod connect_actions;
mod connect_form_render;
mod connect_input;
mod connect_render;
mod connect_state;
mod conversation_actions;
mod editor;
mod file_completion;
mod form_actions;
mod form_build;
mod form_input;
mod form_input_connect;
mod form_state;
mod frame_scheduler;
mod harness_form_state;
mod history_actions;
mod history_view;
mod hit_targets;
mod input;
mod input_clipboard;
mod input_overlays;
mod markdown;
mod markdown_inline;
mod markdown_parse;
mod markdown_table;
mod model_picker_input;
mod overlay_state;
mod pointer;
mod pointer_clicks;
mod pointer_connect_clicks;
mod pointer_tiers_clicks;
mod preference_actions;
mod render;
mod render_approval;
mod render_docks;
mod render_docks_misc;
mod render_form_dock;
mod render_form_fields;
mod render_form_question_parts;
mod render_overlays;
mod render_popups;
mod render_transcript;
mod render_welcome;
mod render_worker_inspector;
mod render_workers;
mod screen_selection;
mod selection;
mod session_bg_results;
mod session_ops;
mod state;
mod state_events;
mod state_updates;
mod terminal_events;
mod terminal_guard;
mod text_input;
mod text_sanitize;
mod theme;
mod tiers_actions;
mod tiers_input;
mod tiers_render;
mod tiers_state;
pub(crate) mod tool_detail;
mod transcript_copy;
mod transcript_folds;
mod tree_overlay;
mod ui_chrome;
mod ui_hover;
mod word_boundary;
mod worker_display;
mod worker_transcript_rows;
mod worker_tree;
mod worker_updates;

use std::io::{self, IsTerminal};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use acpc_core::harness_login::HarnessLoginAttempt;
use acpc_core::{ActiveOrchestration, EventSubscription, LocalEventStore};
use acpc_protocol::events::{Event, SessionEvent};
use crossterm::event::Event as TermEvent;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{broadcast, mpsc};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use rust_i18n::t;

use crate::remote_bridge::LiveBridge;
use crate::strings::{app, connect};
use crate::tui_app::actions::apply_idle_action;
use crate::tui_app::background::{
    BgResult, PendingOpKind, load_startup_snapshot, spawn_load_sessions,
};
use crate::tui_app::bg_results::apply_bg_result;
use crate::tui_app::bridge::{handle_idle_command, recv_bridge};
use crate::tui_app::frame_scheduler::FrameScheduler;
use crate::tui_app::input::{UiAction, handle_key};
use crate::tui_app::input_clipboard::handle_paste;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::pointer::{PointerState, handle_mouse};
use crate::tui_app::session_bg_results::apply_session_bg_result;
use crate::tui_app::session_ops::{
    ActiveSession, SessionBgResult, StartSessionRequest, spawn_start_session,
};
use crate::tui_app::state::{RenderMetrics, TuiState};
use crate::tui_app::terminal_events::{
    next_terminal_event, push_coalesced, spawn_terminal_event_reader,
};
use crate::tui_app::terminal_guard::{TerminalGuard, create_terminal, draw_synchronized};
use crate::tui_app::theme::{ThemeId, set_active_theme};

pub struct AppLaunch {
    pub store: LocalEventStore,
    pub local_cwd: PathBuf,
    pub harness_override: Option<String>,
    pub model_override: Option<String>,
    pub resume_id: Option<Uuid>,
    pub open_resume_picker: bool,
    pub orchestration_override: Option<ActiveOrchestration>,
    pub bridge_host: Option<String>,
    pub bridge_token: Option<String>,
}

pub fn should_use_fullscreen(plain: bool) -> bool {
    !plain && io::stdin().is_terminal() && io::stdout().is_terminal()
}

fn cancel_file_index_scan(state: &mut TuiState) {
    if state.file_scan_cancel.is_none() && !state.file_index_loading {
        return;
    }
    state.file_scan_generation = state.file_scan_generation.wrapping_add(1).max(1);
    if let Some(cancellation) = state.file_scan_cancel.take() {
        cancellation.cancel();
    }
    state.file_index_loading = false;
}

fn maybe_scan_file_index(
    state: &mut TuiState,
    local_cwd: &std::path::Path,
    bg_tx: &mpsc::UnboundedSender<BgResult>,
) {
    let token = crate::tui_app::file_completion::at_token_at_cursor(
        state.editor.text(),
        state.editor.cursor(),
    );
    if state.overlay.is_some() || token.is_none() {
        cancel_file_index_scan(state);
        return;
    }
    if state.file_index_loading {
        return;
    }
    let stale = state
        .file_index_loaded_at
        .map(|loaded| loaded.elapsed().as_secs() > 30)
        .unwrap_or(true);
    if !stale {
        return;
    }
    state.file_scan_generation = state.file_scan_generation.wrapping_add(1).max(1);
    let scan_id = state.file_scan_generation;
    let cancellation = tokio_util::sync::CancellationToken::new();
    state.file_scan_cancel = Some(cancellation.clone());
    state.file_index_loading = true;
    crate::tui_app::background::spawn_file_index_scan(
        local_cwd.to_path_buf(),
        scan_id,
        cancellation,
        bg_tx.clone(),
    );
}

pub async fn run_app(launch: AppLaunch) -> anyhow::Result<()> {
    let AppLaunch {
        store,
        local_cwd,
        harness_override,
        model_override,
        resume_id,
        open_resume_picker,
        orchestration_override,
        bridge_host,
        bridge_token,
    } = launch;

    let mut state = TuiState::new(local_cwd.clone());
    state.history_store = Some(store.clone());
    if let Ok(prompts) = store
        .load_prompt_history(&local_cwd.to_string_lossy(), 100)
        .await
    {
        state.history = prompts;
    }
    let (snapshot, startup_error) = match load_startup_snapshot(&store).await {
        Ok(snapshot) => (snapshot, None),
        Err(error) => (Default::default(), Some(error.to_string())),
    };
    set_active_theme(ThemeId::parse(&snapshot.settings.theme).unwrap_or(ThemeId::Auto));
    state.approval_mode = snapshot.settings.approval_mode.clone();
    let initial_orch = orchestration_override
        .clone()
        .or_else(|| snapshot.settings.active_orchestration());
    if let Some(orch) = initial_orch.clone() {
        state.orchestration = Some(orch);
    }
    state.harness = harness_override
        .clone()
        .or_else(|| {
            snapshot
                .settings
                .lead_harness
                .as_deref()
                .filter(|id| snapshot.harnesses.iter().any(|(known, _)| known == *id))
                .map(str::to_owned)
                .or_else(|| snapshot.harnesses.first().map(|(id, _)| id.clone()))
        })
        .unwrap_or_default();
    state.controls.current_model = model_override
        .clone()
        .or_else(|| {
            if snapshot.settings.lead_harness.as_deref() == Some(state.harness.as_str()) {
                snapshot.settings.lead_model.clone()
            } else {
                None
            }
        })
        .or_else(|| {
            snapshot
                .harnesses
                .iter()
                .find(|(id, _)| id == &state.harness)
                .and_then(|(_, harness)| harness.default_model().map(str::to_owned))
        });
    if let Some(error) = startup_error {
        state.notice = t!(app::STARTUP_SETTINGS_LOAD_FAILED, error = error).into_owned();
    }

    let (bg_tx, mut bg_rx) = mpsc::unbounded_channel::<BgResult>();
    let (sess_tx, mut sess_rx) = mpsc::unbounded_channel::<SessionBgResult>();
    let mut active: Option<ActiveSession> = None;
    let cli_bridge = bridge_host.zip(bridge_token);
    let saved_bridge = if cli_bridge.is_none()
        && snapshot.settings.bridge_enabled
        && let Some(origin) = snapshot.settings.bridge_origin.clone()
    {
        store
            .load_bridge_token()
            .await
            .ok()
            .flatten()
            .map(|token| (origin, token))
    } else {
        None
    };
    let mut bridge_config = cli_bridge.or(saved_bridge);

    state.cached_setup = Some(snapshot.clone());
    spawn_load_sessions(store.clone(), bg_tx.clone());
    if snapshot.harnesses.is_empty() && state.notice.is_empty() {
        state.overlay = Some(Overlay::Connect(Box::new(
            crate::tui_app::connect_state::ConnectScreen::from_snapshot(snapshot.clone(), true),
        )));
        crate::tui_app::background::spawn_reload_setup(None, store.clone(), bg_tx.clone());
    } else if open_resume_picker {
        match store.recent_sessions().await {
            Ok(sessions) => {
                state.cached_sessions = sessions.clone();
                state.overlay = Some(Overlay::Sessions {
                    sessions,
                    selected: 0,
                    scroll: 0,
                    query: Default::default(),
                });
            }
            Err(error) => {
                state.notice = t!(app::RECENT_SESSIONS_LOAD_FAILED, error = error).into_owned();
            }
        }
    } else if let Some(id) = resume_id {
        state.logical_session_id = Some(id);
        if let Some(model) = model_override.clone() {
            state.controls.current_model = Some(model);
        }
        let (op_id, cancel) = state.start_pending_op(
            PendingOpKind::ResumingSession,
            t!(app::OP_RESUMING).into_owned(),
        );
        crate::tui_app::session_ops::spawn_resume_session(
            op_id,
            store.clone(),
            id,
            model_override.clone(),
            initial_orch.clone(),
            None,
            cancel,
            sess_tx.clone(),
        );
    } else if bridge_config.is_some() {
        let target_label = state.harness.clone();
        let (op_id, cancel) = state.start_pending_op(
            PendingOpKind::ConnectingSession,
            t!(connect::CONNECTING_TO, id = target_label).into_owned(),
        );
        spawn_start_session(
            store.clone(),
            StartSessionRequest {
                op_id,
                local_cwd: local_cwd.clone(),
                harness_id: harness_override
                    .or_else(|| (!state.harness.is_empty()).then_some(state.harness.clone())),
                model_id: model_override.or_else(|| state.controls.current_model.clone()),
                orchestration: initial_orch.clone(),
                notice: t!(connect::CONNECTED_NOTICE, id = target_label).into_owned(),
                initial_prompt: None,
            },
            cancel,
            sess_tx.clone(),
        );
    }

    let mut guard = Some(TerminalGuard::enter()?);
    let mut terminal = create_terminal()?;

    let (event_tx, mut event_rx) = mpsc::channel(256);
    let input_cancel = CancellationToken::new();
    spawn_terminal_event_reader(event_tx, input_cancel.clone());

    let mut login_attempt: Option<HarnessLoginAttempt> = None;
    let mut bridge: Option<LiveBridge> = None;
    let mut quitting = false;
    let mut dirty = true;
    let mut force_full_redraw = false;
    let mut event_subscription: Option<(Uuid, EventSubscription)> = None;
    let mut decision_subscription: Option<(Uuid, broadcast::Receiver<SessionEvent>)> = None;
    let mut subscription_failed_for: Option<Uuid> = None;
    let mut scheduler = FrameScheduler::new();
    let mut pointer = PointerState::default();
    let mut last_metrics = RenderMetrics::default();

    let result = loop {
        if quitting {
            break Ok(());
        }
        let active_id = active.as_ref().map(|live| live.logical_session_id);
        if event_subscription.as_ref().map(|(id, _)| *id) != active_id {
            event_subscription = None;
        }
        if decision_subscription.as_ref().map(|(id, _)| *id) != active_id {
            decision_subscription = None;
        }
        if decision_subscription.is_none()
            && let Some(live) = active.as_mut()
            && let Some(receiver) = live.decision_events.take()
        {
            decision_subscription = Some((live.logical_session_id, receiver));
        }
        if let Some(id) = active_id
            && event_subscription.is_none()
            && subscription_failed_for != Some(id)
        {
            match store.subscribe(id, state.last_seq).await {
                Ok(subscription) => {
                    event_subscription = Some((id, subscription));
                    dirty = true;
                }
                Err(error) => {
                    subscription_failed_for = Some(id);
                    state.notice = t!(app::HISTORY_SUBSCRIPTION_FAILED, error = error).into_owned();
                    dirty = true;
                }
            }
        }
        if login_attempt.is_some() && poll_login(&mut login_attempt, &mut state).await {
            dirty = true;
        }
        let driver_stopped = match active.as_ref() {
            Some(live) => live.live.driver_error().await,
            None => None,
        };
        if let Some(error) = driver_stopped {
            if let Some(old) = active.take() {
                old.shutdown().await;
            }
            if let Some(old_bridge) = bridge.take() {
                old_bridge.cancel.cancel();
                state.bridge_active = false;
            }
            event_subscription = None;
            decision_subscription = None;
            state.notice = t!(app::SESSION_DRIVER_STOPPED, error = error).into_owned();
            state.active_turn = None;
            state.turn_started_at = None;
            state.queued_count = 0;
            state.pending_permissions.clear();
            state.approval_selected = 0;
            state.approval_scroll = 0;
            state.pending_forms.clear();
            state.session_connected = false;
            dirty = true;
        }
        if state.prune_expired_toast() {
            dirty = true;
        }
        if dirty || force_full_redraw {
            if let Err(error) = draw_synchronized(&mut terminal, force_full_redraw, |frame| {
                render::draw(frame, &state, &mut last_metrics);
            }) {
                break Err(error.into());
            }
            dirty = false;
            force_full_redraw = false;
        }
        if let Some(live) = bridge.as_ref() {
            use crate::remote_bridge::BridgeStatus;
            let status = *live.status.borrow();
            state.bridge_reconnecting = matches!(status, BridgeStatus::Reconnecting);
            state.bridge_auth_failed = matches!(status, BridgeStatus::AuthFailed);
            if state.bridge_auth_failed {
                state.bridge_active = false;
            }
        } else {
            state.bridge_reconnecting = false;
            state.bridge_auth_failed = false;
        }
        tokio::select! {
            _ = scheduler.next_wakeup(&state, login_attempt.is_some()) => {
                state.tick = state.tick.wrapping_add(1);
                dirty = true;
            }
            batch = next_history_batch(&mut event_subscription) => {
                match batch {
                    Ok(batch) => {
                        for event in batch.iter() {
                            state.session_history.remember_live(event);
                            state.apply_event(event);
                        }
                        auto_open_pending_form(active.as_ref(), &mut state).await;
                    }
                    Err(error) => {
                        if let Some((id, _)) = event_subscription.take() {
                            subscription_failed_for = Some(id);
                        }
                        state.notice = t!(app::HISTORY_SUBSCRIPTION_FAILED, error = error).into_owned();
                    }
                }
                dirty = true;
            }
            decision_event = next_decision_event(&mut decision_subscription) => {
                let refresh_form = match decision_event {
                    Ok(event) => matches!(event.event, Event::ElicitationRequested { .. }),
                    Err(RecvError::Lagged(_)) => true,
                    Err(RecvError::Closed) => {
                        decision_subscription = None;
                        false
                    }
                };
                if refresh_form {
                    auto_open_pending_form(active.as_ref(), &mut state).await;
                }
                dirty = true;
            }
            Some(bg) = bg_rx.recv() => {
                apply_bg_result(bg, &mut state);
                while let Ok(more) = bg_rx.try_recv() {
                    apply_bg_result(more, &mut state);
                }
                dirty = true;
            }
            Some(sess_res) = sess_rx.recv() => {
                apply_session_bg_result(
                    sess_res,
                    &mut active,
                    &mut bridge,
                    &bridge_config,
                    &store,
                    &local_cwd,
                    &bg_tx,
                    &mut state,
                )
                .await;
                dirty = true;
            }
            first_ev = next_terminal_event(&mut event_rx) => {
                let batch = drain_and_coalesce_events(first_ev, &mut event_rx);
                for ev in batch {
                    let (action, changed) = match ev {
                        TermEvent::Resize(_, _) | TermEvent::FocusGained => {
                            force_full_redraw = true;
                            (UiAction::None, true)
                        }
                        TermEvent::Paste(text) => {
                            handle_paste(&mut state, &text);
                            (UiAction::None, true)
                        }
                        TermEvent::Mouse(mouse) => {
                            handle_mouse(&mut state, mouse, &last_metrics, &mut pointer)
                        }
                        TermEvent::Key(key)
                            if key.kind != crossterm::event::KeyEventKind::Release =>
                        {
                            (handle_key(&mut state, key, &last_metrics), true)
                        }
                        _ => (UiAction::None, false),
                    };
                    maybe_scan_file_index(&mut state, &local_cwd, &bg_tx);
                    if !matches!(action, UiAction::None) {
                        apply_idle_action(
                            action,
                            &mut active,
                            &store,
                            &local_cwd,
                            &mut bridge,
                            &mut bridge_config,
                            &mut login_attempt,
                            &bg_tx,
                            &sess_tx,
                            &mut state,
                            &last_metrics,
                            &mut quitting,
                        )
                        .await;
                        dirty = true;
                        if quitting {
                            break;
                        }
                    } else if changed {
                        dirty = true;
                    }
                }
            }
            Some(cmd) = recv_bridge(&mut bridge) => {
                if let Some(live) = active.as_mut() {
                    handle_idle_command(cmd, live, &store, &local_cwd, &mut state, &sess_tx).await;
                    dirty = true;
                }
            }
        }
    };

    drop(guard.take());
    input_cancel.cancel();
    if let Some(op) = state.pending_op.take() {
        op.cancel.cancel();
    }
    if let Some(attempt) = login_attempt {
        attempt.cancel();
    }
    if let Some(bridge) = bridge {
        bridge.cancel.cancel();
    }
    if let Some(live) = active {
        let _ = tokio::time::timeout(Duration::from_millis(250), live.shutdown()).await;
    }
    result
}

pub(super) fn drain_and_coalesce_events(
    first: TermEvent,
    events: &mut mpsc::Receiver<TermEvent>,
) -> Vec<TermEvent> {
    let mut batch = Vec::with_capacity(8);
    push_coalesced(&mut batch, first);
    while batch.len() < 64 {
        let Ok(next) = events.try_recv() else {
            break;
        };
        push_coalesced(&mut batch, next);
    }
    batch
}

async fn poll_login(attempt: &mut Option<HarnessLoginAttempt>, state: &mut TuiState) -> bool {
    let Some(active) = attempt.as_ref() else {
        return false;
    };
    let status = active.status().await;
    if let Some(Overlay::Connect(connect)) = state.overlay.as_mut()
        && let Some((_, shown)) = connect.login.as_mut()
        && *shown != status
    {
        *shown = status;
        return true;
    }
    false
}

async fn next_history_batch(
    subscription: &mut Option<(Uuid, EventSubscription)>,
) -> anyhow::Result<Arc<[SessionEvent]>> {
    match subscription {
        Some((_, subscription)) => subscription.next_batch().await,
        None => std::future::pending().await,
    }
}

async fn auto_open_pending_form(active: Option<&ActiveSession>, state: &mut TuiState) {
    if !state.pending_forms.is_empty() && state.overlay.is_none() && !state.form_minimized {
        crate::tui_app::session_ops::open_pending_form(active, state).await;
    }
}

async fn next_decision_event(
    subscription: &mut Option<(Uuid, broadcast::Receiver<SessionEvent>)>,
) -> Result<SessionEvent, RecvError> {
    match subscription {
        Some((_, subscription)) => subscription.recv().await,
        None => std::future::pending().await,
    }
}
