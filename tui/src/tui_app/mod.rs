mod bridge;
mod input;
mod render;
mod state;
mod turn_runner;

use std::io::{self, IsTerminal};
use std::time::Duration;

use acpc_core::approvals::DecisionBroker;
use acpc_core::handoff::{HandoffSource, prepare_switch};
use acpc_core::harness_login::HarnessLoginAttempt;
use acpc_core::orchestration::OrchestrationSession;
use acpc_core::registry::Harness;
use acpc_core::turn_queue::TurnQueue;
use acpc_core::{LocalEventStore, Session};
use crossterm::event::{self, Event as TermEvent};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::terminal_session::TerminalSessionContext;
use crate::tui_app::bridge::{handle_idle_command, open_bridge, recv_bridge};
use crate::tui_app::input::{UiAction, handle_key};
use crate::tui_app::state::{Overlay, TuiState};
use crate::tui_app::turn_runner::{TurnRunContext, run_turn};

struct TerminalGuard;

impl TerminalGuard {
    fn enter() -> anyhow::Result<Self> {
        enable_raw_mode()?;
        execute!(io::stdout(), EnterAlternateScreen)?;
        Ok(Self)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
    }
}

pub fn should_use_fullscreen(plain: bool) -> bool {
    !plain && io::stdin().is_terminal() && io::stdout().is_terminal()
}

pub async fn run_fullscreen(
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    orchestration: Option<(&str, Option<&str>)>,
    context: &mut TerminalSessionContext<'_>,
) -> anyhow::Result<()> {
    let tier_label = match orchestration {
        Some((_, Some(_))) => "3-tier".to_owned(),
        Some((_, None)) => "2-tier".to_owned(),
        None => "1-tier".to_owned(),
    };
    let mut bridge = open_bridge(session, store, logical_session_id, context).await;
    let mut state = TuiState::new(
        logical_session_id,
        context.current_harness.clone(),
        tier_label,
        bridge.is_some(),
        session.controls().clone(),
    );
    refresh_events(store, logical_session_id, &mut state).await;

    let _guard = TerminalGuard::enter()?;
    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;

    let (key_tx, mut key_rx) = mpsc::channel(64);
    let key_stop = tokio_util::sync::CancellationToken::new();
    let reader_stop = key_stop.clone();
    std::thread::Builder::new()
        .name("acpc-tui-keys".into())
        .spawn(move || {
            while !reader_stop.is_cancelled() {
                if event::poll(Duration::from_millis(50)).unwrap_or(false)
                    && let Ok(TermEvent::Key(key)) = event::read()
                    && key_tx.blocking_send(key).is_err()
                {
                    break;
                }
            }
        })?;

    let mut broker = DecisionBroker::new((*store).clone(), logical_session_id);
    let queue = TurnQueue::new((*store).clone(), logical_session_id);
    let mut store_watch = store.watch();
    let mut orch_session = OrchestrationSession::default();
    let mut login_attempt: Option<HarnessLoginAttempt> = None;
    let mut deferred_switch: Option<String> = None;
    let mut quitting = false;
    let mut dirty = true;

    let result = loop {
        refresh_events(store, logical_session_id, &mut state).await;
        if poll_login(&mut login_attempt, &mut state).await {
            dirty = true;
        }
        if dirty {
            if let Err(error) = terminal.draw(|frame| render::draw(frame, &state)) {
                break Err(error.into());
            }
            dirty = false;
        }
        if quitting {
            break Ok(());
        }
        if let Some(target) = deferred_switch.take() {
            perform_switch(
                session,
                store,
                logical_session_id,
                context,
                &target,
                &mut broker,
                &mut state,
            )
            .await;
            dirty = true;
            continue;
        }
        if let Some(turn) = queue.begin_next().await? {
            state.active_turn = Some(turn.id);
            let _ = terminal.draw(|frame| render::draw(frame, &state));
            let outcome = run_turn(
                &turn,
                TurnRunContext {
                    terminal: &mut terminal,
                    session,
                    store,
                    store_watch: &mut store_watch,
                    logical_session_id,
                    queue: &queue,
                    broker: &broker,
                    orchestration,
                    orch_session: &mut orch_session,
                    context,
                    key_rx: &mut key_rx,
                    bridge: &mut bridge,
                    state: &mut state,
                    quitting: &mut quitting,
                    deferred_switch: &mut deferred_switch,
                },
            )
            .await;
            if let Err(error) = outcome {
                let _ = queue.discard_waiting().await;
                break Err(error);
            }
            state.controls = session.controls().clone();
            dirty = true;
            continue;
        }
        tokio::select! {
            changed = store_watch.changed() => {
                if changed.is_ok() {
                    dirty = true;
                }
            }
            _ = tokio::time::sleep(Duration::from_millis(250)), if login_attempt.is_some() => {
                dirty = true;
            }
            _ = session.wait_remote_closed() => {
                if let Ok(binding) = store.latest_binding(logical_session_id).await
                    && binding.native_session_id == session.native_id
                    && binding.harness_id == *context.current_harness
                {
                    state.notice = "Remote harness disconnected; reconnecting...".to_owned();
                    let _ = terminal.draw(|frame| render::draw(frame, &state));
                    match session.recover_remote(&binding.cwd).await {
                        Ok(recovered) => {
                            std::mem::replace(session, recovered).shutdown().await;
                            state.notice = "Remote harness reconnected.".to_owned();
                            dirty = true;
                        }
                        Err(error) => break Err(error),
                    }
                }
            }
            Some(key) = key_rx.recv() => {
                let action = handle_key(&mut state, key);
                apply_idle_action(
                    action,
                    session,
                    store,
                    logical_session_id,
                    &queue,
                    &mut broker,
                    context,
                    &mut login_attempt,
                    &mut state,
                    &mut quitting,
                )
                .await;
                dirty = true;
            }
            Some(cmd) = recv_bridge(&mut bridge) => {
                handle_idle_command(
                    cmd,
                    session,
                    store,
                    logical_session_id,
                    &queue,
                    &mut broker,
                    context,
                    &mut state,
                )
                .await;
                dirty = true;
            }
        }
    };

    key_stop.cancel();
    if let Some(attempt) = login_attempt {
        attempt.cancel();
    }
    if let Some(bridge) = bridge {
        bridge.cancel.cancel();
    }
    orch_session.shutdown().await;
    result
}

#[allow(clippy::too_many_arguments)]
async fn apply_idle_action(
    action: UiAction,
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    queue: &TurnQueue,
    broker: &mut DecisionBroker,
    context: &mut TerminalSessionContext<'_>,
    login_attempt: &mut Option<HarnessLoginAttempt>,
    state: &mut TuiState,
    quitting: &mut bool,
) {
    match action {
        UiAction::None | UiAction::CancelTurn => {}
        UiAction::Quit => *quitting = true,
        UiAction::SubmitPrompt(text) => {
            if let Err(error) = queue.submit(text).await {
                state.notice = format!("Prompt error: {error}");
            }
        }
        UiAction::ResolvePermission(id, decision) => {
            let _ = broker.resolve(id, decision).await;
        }
        UiAction::ResolveForm(id, decision) => {
            let _ = broker.resolve_form(id, decision).await;
        }
        UiAction::OpenSwitchOverlay => {
            let registry = context.registry.snapshot().await;
            let harnesses = registry.harnesses.keys().cloned().collect();
            state.overlay = Some(Overlay::SwitchHarness {
                harnesses,
                selected: 0,
            });
        }
        UiAction::SwitchHarness(target) => {
            perform_switch(
                session,
                store,
                logical_session_id,
                context,
                &target,
                broker,
                state,
            )
            .await;
        }
        UiAction::SelectModel(model_id) => match session.set_model(&model_id).await {
            Ok(()) => {
                state.controls = session.controls().clone();
                state.notice = format!("Model set to {model_id}.");
            }
            Err(error) => {
                state.notice = format!("Model update failed: {error}");
            }
        },
        UiAction::StartLogin => {
            let registry = context.registry.snapshot().await;
            let harness_name = context.current_harness.clone();
            match registry.harness(&harness_name) {
                Ok(harness) => match (harness.login(), harness.env()) {
                    (Some(config), Some(env)) => match HarnessLoginAttempt::start(config, env) {
                        Ok(attempt) => {
                            let status = attempt.status().await;
                            *login_attempt = Some(attempt);
                            state.overlay = Some(Overlay::Login {
                                harness: harness_name,
                                status,
                            });
                        }
                        Err(error) => state.notice = format!("Login failed: {error}"),
                    },
                    _ => {
                        state.notice = "Current harness has no configured login command.".to_owned()
                    }
                },
                Err(error) => state.notice = format!("Login failed: {error}"),
            }
        }
    }
}

pub(super) async fn perform_switch(
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    context: &mut TerminalSessionContext<'_>,
    target: &str,
    broker: &mut DecisionBroker,
    state: &mut TuiState,
) {
    if target.is_empty() || target == context.current_harness.as_str() {
        return;
    }
    let registry = match context.registry.refresh().await {
        Ok(registry) => registry,
        Err(error) => {
            state.notice = format!("Switch failed: {error}");
            return;
        }
    };
    match prepare_switch(
        store,
        logical_session_id,
        registry.as_ref(),
        context.local_cwd,
        HandoffSource {
            harness_id: context.current_harness.as_str(),
            is_local: context.current_is_local,
        },
        target,
    )
    .await
    {
        Ok(replacement) => {
            state.controls = replacement.controls().clone();
            let old = std::mem::replace(session, replacement);
            old.shutdown().await;
            *context.current_harness = target.to_owned();
            context.current_is_local =
                matches!(registry.harness(target), Ok(Harness::Stdio { .. }));
            *broker = DecisionBroker::new((*store).clone(), logical_session_id);
            state.harness = target.to_owned();
            state.notice = format!("Switched to {target}.");
        }
        Err(error) => {
            state.notice = format!("Switch failed: {error}");
        }
    }
}

pub(super) async fn refresh_events(
    store: &LocalEventStore,
    logical_session_id: Uuid,
    state: &mut TuiState,
) {
    if let Ok(events) = store.replay(logical_session_id, state.last_seq).await {
        for event in &events {
            state.apply_event(event);
        }
    }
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
