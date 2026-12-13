mod actions;
mod background;
mod bg_results;
mod bridge;
mod clipboard;
mod command_line;
mod commands;
mod editor;
mod form_state;
mod frame_scheduler;
mod input;
mod input_overlays;
mod markdown;
mod overlay_state;
mod pointer;
mod pointer_clicks;
mod render;
mod render_docks;
mod render_overlays;
mod render_transcript;
mod selection;
mod session_ops;
mod setup_form_input;
mod setup_input;
mod setup_models_render;
mod setup_render;
mod setup_steps_render;
mod state;
mod text_input;
mod theme;
mod turn_runner;
mod ui_chrome;

use std::io::{self, IsTerminal};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use acpc_core::harness_login::HarnessLoginAttempt;
use acpc_core::{ActiveOrchestration, LocalEventStore};
use crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    Event as TermEvent,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::remote_bridge::LiveBridge;
use crate::tui_app::actions::{apply_idle_action, toggle_copy_mode};
use crate::tui_app::background::{BgResult, load_setup_snapshot, spawn_load_sessions};
use crate::tui_app::bg_results::{apply_bg_result, apply_session_bg_result};
use crate::tui_app::bridge::{handle_idle_command, recv_bridge};
use crate::tui_app::frame_scheduler::FrameScheduler;
use crate::tui_app::input::{UiAction, handle_key, handle_paste};
use crate::tui_app::overlay_state::{Overlay, SetupScreen, SetupStep};
use crate::tui_app::pointer::{PointerState, handle_mouse};
use crate::tui_app::session_ops::{
    ActiveSession, SessionBgResult, StartSessionRequest, SwitchHarnessRequest, refresh_events,
    spawn_resume_session, spawn_start_session, spawn_switch_harness,
};
use crate::tui_app::state::{RenderMetrics, TuiState};
use crate::tui_app::turn_runner::{TurnRunContext, run_turn};

pub struct AppLaunch {
    pub store: LocalEventStore,
    pub local_cwd: PathBuf,
    pub harness_override: Option<String>,
    pub model_override: Option<String>,
    pub import_native: Option<String>,
    pub resume_id: Option<Uuid>,
    pub open_resume_picker: bool,
    pub orchestration_override: Option<ActiveOrchestration>,
    pub bridge_host: Option<String>,
    pub bridge_token: Option<String>,
}

struct TerminalGuard;

impl TerminalGuard {
    fn enter() -> anyhow::Result<Self> {
        enable_raw_mode()?;
        execute!(
            io::stdout(),
            EnterAlternateScreen,
            EnableBracketedPaste,
            EnableMouseCapture
        )?;
        Ok(Self)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = execute!(
            io::stdout(),
            DisableMouseCapture,
            DisableBracketedPaste,
            LeaveAlternateScreen
        );
        let _ = disable_raw_mode();
    }
}

pub fn should_use_fullscreen(plain: bool) -> bool {
    !plain && io::stdin().is_terminal() && io::stdout().is_terminal()
}

pub async fn run_app(launch: AppLaunch) -> anyhow::Result<()> {
    let AppLaunch {
        store,
        local_cwd,
        harness_override,
        model_override,
        import_native,
        resume_id,
        open_resume_picker,
        orchestration_override,
        bridge_host,
        bridge_token,
    } = launch;

    let mut state = TuiState::new(local_cwd.clone());
    let snapshot = load_setup_snapshot(&store).await;
    let initial_orch = orchestration_override.or_else(|| snapshot.settings.active_orchestration());
    if let Some(orch) = initial_orch {
        state.show_workers_pane = true;
        state.orchestration = Some(orch);
    }

    let (bg_tx, mut bg_rx) = mpsc::unbounded_channel::<BgResult>();
    let (sess_tx, mut sess_rx) = mpsc::unbounded_channel::<SessionBgResult>();
    let mut active: Option<ActiveSession> = None;
    let mut pending_bridge = bridge_host.zip(bridge_token);

    state.cached_setup = Some(snapshot.clone());
    spawn_load_sessions(store.clone(), bg_tx.clone());
    if snapshot.harnesses.is_empty() {
        let setup = SetupScreen::from_snapshot(snapshot, true, SetupStep::Harnesses, "", None);
        state.overlay = Some(Overlay::Setup(Box::new(setup)));
    } else if open_resume_picker {
        let sessions = store.recent_sessions().await.unwrap_or_default();
        state.cached_sessions = sessions.clone();
        state.overlay = Some(Overlay::Sessions {
            sessions,
            selected: 0,
            scroll: 0,
        });
    } else if let Some(id) = resume_id {
        let (op_id, cancel) = state.start_pending_op("Resuming session...");
        spawn_resume_session(
            op_id,
            store.clone(),
            id,
            model_override,
            cancel,
            sess_tx.clone(),
        );
    } else {
        let target_label = harness_override
            .clone()
            .or_else(|| snapshot.settings.lead_harness.clone())
            .or_else(|| snapshot.harnesses.first().map(|(id, _)| id.clone()))
            .unwrap_or_else(|| "harness".to_owned());
        let (op_id, cancel) = state.start_pending_op(format!("Connecting to '{target_label}'..."));
        spawn_start_session(
            store.clone(),
            StartSessionRequest {
                op_id,
                local_cwd: local_cwd.clone(),
                harness_id: harness_override,
                model_id: model_override,
                import_native,
                notice: format!("Connected to '{target_label}'."),
            },
            cancel,
            sess_tx.clone(),
        );
    }

    let mut guard = Some(TerminalGuard::enter()?);
    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;

    let (event_tx, mut event_rx) = mpsc::channel(256);
    let reader_stop = tokio_util::sync::CancellationToken::new();
    let stop_clone = reader_stop.clone();
    std::thread::Builder::new()
        .name("acpc-tui-input".into())
        .spawn(move || {
            while !stop_clone.is_cancelled() {
                if event::poll(Duration::from_millis(10)).unwrap_or(false)
                    && let Ok(ev) = event::read()
                    && matches!(
                        ev,
                        TermEvent::Key(_)
                            | TermEvent::Mouse(_)
                            | TermEvent::Paste(_)
                            | TermEvent::Resize(_, _)
                    )
                    && event_tx.blocking_send(ev).is_err()
                {
                    break;
                }
            }
        })?;

    let mut store_watch = store.watch();
    let mut login_attempt: Option<HarnessLoginAttempt> = None;
    let mut bridge: Option<LiveBridge> = None;
    let mut deferred_switch: Option<String> = None;
    let mut quitting = false;
    let mut dirty = true;
    let mut needs_event_refresh = false;
    let mut needs_queue_check = false;
    let mut scheduler = FrameScheduler::new();
    let mut pointer = PointerState::default();
    let mut last_metrics = RenderMetrics::default();

    let result = loop {
        if quitting {
            break Ok(());
        }
        if needs_event_refresh {
            needs_event_refresh = false;
            if let Some(live) = active.as_ref() {
                refresh_events(&store, live.logical_session_id, &mut state).await;
                dirty = true;
            }
        }
        if login_attempt.is_some() && poll_login(&mut login_attempt, &mut state).await {
            dirty = true;
        }
        if state.prune_expired_toast() {
            dirty = true;
        }
        if dirty {
            if let Err(error) = terminal.draw(|frame| {
                render::draw(frame, &state, &mut last_metrics);
            }) {
                break Err(error.into());
            }
            dirty = false;
        }
        if let (Some(live), Some(target)) = (active.as_ref(), deferred_switch.take()) {
            let (op_id, cancel) = state.start_pending_op(format!("Switching to '{target}'..."));
            spawn_switch_harness(
                store.clone(),
                SwitchHarnessRequest {
                    op_id,
                    logical_session_id: live.logical_session_id,
                    local_cwd: local_cwd.clone(),
                    from_harness: state.harness.clone(),
                    target,
                    post_model: None,
                },
                cancel,
                sess_tx.clone(),
            );
            dirty = true;
            continue;
        }
        if needs_queue_check {
            needs_queue_check = false;
            if let Some(live) = active.as_mut()
                && let Some(turn) = live.queue.begin_next().await?
            {
                state.active_turn = Some(turn.id);
                state.turn_started_at = Some(Instant::now());
                let mut toggle_copy = false;
                let outcome = run_turn(
                    &turn,
                    TurnRunContext {
                        terminal: &mut terminal,
                        active: live,
                        store: &store,
                        store_watch: &mut store_watch,
                        local_cwd: &local_cwd,
                        event_rx: &mut event_rx,
                        bridge: &mut bridge,
                        state: &mut state,
                        pointer: &mut pointer,
                        last_metrics: &mut last_metrics,
                        quitting: &mut quitting,
                        deferred_switch: &mut deferred_switch,
                        toggle_copy_mode: &mut toggle_copy,
                    },
                )
                .await;
                if quitting {
                    break Ok(());
                }
                if toggle_copy {
                    toggle_copy_mode(&mut state);
                }
                state.controls = live.session.controls().clone();
                if let Err(error) = outcome {
                    let _ = live.queue.discard_waiting().await;
                    state.push_system(format!("Turn error: {error}"));
                }
                needs_event_refresh = true;
                needs_queue_check = true;
                dirty = true;
                continue;
            }
        }

        tokio::select! {
            _ = scheduler.next_wakeup(&state, login_attempt.is_some()) => {
                state.tick = state.tick.wrapping_add(1);
                dirty = true;
            }
            changed = store_watch.changed() => {
                if changed.is_ok() {
                    needs_event_refresh = true;
                }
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
                    &mut pending_bridge,
                    &store,
                    &local_cwd,
                    &mut state,
                )
                .await;
                needs_event_refresh = true;
                needs_queue_check = true;
                dirty = true;
            }
            Some(first_ev) = event_rx.recv() => {
                let batch = drain_and_coalesce_events(first_ev, &mut event_rx);
                for ev in batch {
                    let (action, changed) = match ev {
                        TermEvent::Resize(_, _) => (UiAction::None, true),
                        TermEvent::Paste(text) => {
                            handle_paste(&mut state, &text);
                            (UiAction::None, true)
                        }
                        TermEvent::Mouse(mouse) => {
                            handle_mouse(&mut state, mouse, &last_metrics, &mut pointer)
                        }
                        TermEvent::Key(key) => (handle_key(&mut state, key, &last_metrics), true),
                        _ => (UiAction::None, false),
                    };
                    if !matches!(action, UiAction::None) {
                        if matches!(action, UiAction::SubmitPrompt(_)) {
                            needs_queue_check = true;
                        }
                        apply_idle_action(
                            action,
                            &mut active,
                            &store,
                            &local_cwd,
                            &mut bridge,
                            &mut login_attempt,
                            &bg_tx,
                            &sess_tx,
                            &mut state,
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
                    handle_idle_command(cmd, live, &store, &local_cwd, &mut state).await;
                    needs_queue_check = true;
                    dirty = true;
                }
            }
        }
    };

    drop(guard.take());
    reader_stop.cancel();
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
    rx: &mut mpsc::Receiver<TermEvent>,
) -> Vec<TermEvent> {
    let mut batch = Vec::with_capacity(8);
    push_coalesced(&mut batch, first);
    while let Ok(next) = rx.try_recv() {
        push_coalesced(&mut batch, next);
        if batch.len() >= 64 {
            break;
        }
    }
    batch
}

fn push_coalesced(batch: &mut Vec<TermEvent>, ev: TermEvent) {
    if let Some(last) = batch.last_mut() {
        match (last, &ev) {
            (TermEvent::Resize(_, _), TermEvent::Resize(_, _)) => {
                *batch.last_mut().unwrap() = ev;
                return;
            }
            (TermEvent::Mouse(prev), TermEvent::Mouse(next))
                if matches!(
                    (prev.kind, next.kind),
                    (
                        crossterm::event::MouseEventKind::Moved,
                        crossterm::event::MouseEventKind::Moved
                    ) | (
                        crossterm::event::MouseEventKind::Drag(crossterm::event::MouseButton::Left),
                        crossterm::event::MouseEventKind::Drag(crossterm::event::MouseButton::Left)
                    )
                ) =>
            {
                *prev = *next;
                return;
            }
            _ => {}
        }
    }
    batch.push(ev);
}

async fn poll_login(attempt: &mut Option<HarnessLoginAttempt>, state: &mut TuiState) -> bool {
    let Some(active) = attempt.as_ref() else {
        return false;
    };
    let status = active.status().await;
    if let Some(Overlay::Login {
        status: ref mut shown,
        ..
    }) = state.overlay
        && *shown != status
    {
        *shown = status;
        return true;
    }
    false
}
