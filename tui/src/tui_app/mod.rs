mod input;
mod render;
mod state;

use std::io::{self, IsTerminal};
use std::time::Duration;

use acpc_core::approvals::DecisionBroker;
use acpc_core::handoff::{HandoffSource, prepare_switch};
use acpc_core::harness_login::HarnessLoginAttempt;
use acpc_core::orchestration::{OrchestrationConfig, OrchestrationSession};
use acpc_core::registry::Harness;
use acpc_core::turn_queue::{TurnOutcome, TurnQueue};
use acpc_core::{LocalEventStore, Session};
use acpc_protocol::events::Event;
use acpc_protocol::remote_work::BridgeServerMessage;
use crossterm::event::{self, Event as TermEvent};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use serde_json::json;
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::remote_bridge::{
    BridgeCommand, BridgeRegistration, LiveBridge, error_payload, reply_bridge, start_bridge,
};
use crate::terminal_session::TerminalSessionContext;
use crate::tui_app::input::{UiAction, handle_key};
use crate::tui_app::state::{Overlay, TuiState};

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
    if let Ok(existing) = store.replay(logical_session_id, 0).await {
        for event in &existing {
            state.apply_event(event);
        }
    }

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
    let mut orch_session = OrchestrationSession::default();
    let mut login_attempt: Option<HarnessLoginAttempt> = None;
    let mut deferred_switch: Option<String> = None;
    let mut quitting = false;
    let mut tick = tokio::time::interval(Duration::from_millis(60));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    let result = loop {
        refresh_events(store, logical_session_id, &mut state).await;
        poll_login(&mut login_attempt, &mut state).await;
        if let Err(error) = terminal.draw(|frame| render::draw(frame, &state)) {
            break Err(error.into());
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
            continue;
        }
        if let Some(turn) = queue.begin_next().await? {
            state.active_turn = Some(turn.id);
            let turn_outcome = run_turn_in_tui(
                &mut terminal,
                session,
                store,
                logical_session_id,
                &turn,
                &queue,
                &broker,
                orchestration,
                &mut orch_session,
                context,
                &mut key_rx,
                &mut bridge,
                &mut state,
                &mut quitting,
                &mut deferred_switch,
            )
            .await;
            if let Err(error) = turn_outcome {
                let _ = queue.discard_waiting().await;
                break Err(error);
            }
            state.controls = session.controls().clone();
            continue;
        }
        tokio::select! {
            _ = tick.tick() => {}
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
            }
            Some(cmd) = recv_bridge(&mut bridge) => {
                handle_bridge_command(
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
async fn run_turn_in_tui(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    turn: &acpc_core::turn_queue::QueuedTurn,
    queue: &TurnQueue,
    broker: &DecisionBroker,
    orchestration: Option<(&str, Option<&str>)>,
    orch_session: &mut OrchestrationSession,
    context: &TerminalSessionContext<'_>,
    key_rx: &mut mpsc::Receiver<event::KeyEvent>,
    bridge: &mut Option<LiveBridge>,
    state: &mut TuiState,
    quitting: &mut bool,
    deferred_switch: &mut Option<String>,
) -> anyhow::Result<()> {
    let mut tick = tokio::time::interval(Duration::from_millis(60));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    if let Some((worker, middle)) = orchestration {
        let registry = context.registry.snapshot().await;
        let update_store = store.clone();
        let prompt = orch_session.run_turn(
            session,
            OrchestrationConfig {
                registry: registry.as_ref(),
                local_cwd: context.local_cwd,
                middle,
                worker,
            },
            &turn.text,
            async move |event| {
                update_store
                    .append(
                        logical_session_id,
                        Event::OrchestrationUpdate {
                            session_id: event.session_id,
                            update: event.update,
                        },
                    )
                    .await?;
                Ok(())
            },
        );
        tokio::pin!(prompt);
        let outcome = loop {
            tokio::select! {
                result = &mut prompt => break result,
                _ = tick.tick() => {
                    refresh_events(store, logical_session_id, state).await;
                    let _ = terminal.draw(|frame| render::draw(frame, state));
                }
                Some(key) = key_rx.recv() => {
                    match handle_key(state, key) {
                        UiAction::Quit => *quitting = true,
                        UiAction::SubmitPrompt(text) => {
                            let _ = queue.submit(text).await;
                        }
                        UiAction::SwitchHarness(target) => *deferred_switch = Some(target),
                        _ => {}
                    }
                }
            }
        };
        let final_outcome = match outcome {
            Ok(()) => TurnOutcome::Finished,
            Err(_) => TurnOutcome::Failed,
        };
        queue.finish(turn.id, final_outcome).await?;
        return outcome;
    }

    let update_store = store.clone();
    let prompt = session.prompt_controlled(
        &turn.text,
        Some(broker),
        turn.cancellation.clone(),
        async move |update| {
            update_store
                .append(logical_session_id, Event::AgentUpdate { update })
                .await?;
            Ok(())
        },
    );
    tokio::pin!(prompt);
    let outcome = loop {
        tokio::select! {
            result = &mut prompt => break result,
            _ = tick.tick() => {
                refresh_events(store, logical_session_id, state).await;
                let _ = terminal.draw(|frame| render::draw(frame, state));
            }
            Some(key) = key_rx.recv() => {
                match handle_key(state, key) {
                    UiAction::Quit => {
                        *quitting = true;
                        let _ = queue.cancel_active(turn.id).await;
                    }
                    UiAction::CancelTurn => {
                        let _ = queue.cancel_active(turn.id).await;
                    }
                    UiAction::SubmitPrompt(text) => {
                        let _ = queue.submit(text).await;
                    }
                    UiAction::ResolvePermission(id, decision) => {
                        let _ = broker.resolve(id, decision).await;
                    }
                    UiAction::ResolveForm(id, decision) => {
                        let _ = broker.resolve_form(id, decision).await;
                    }
                    UiAction::SwitchHarness(target) => {
                        state.notice = format!("Switch to {target} deferred until turn finishes.");
                        *deferred_switch = Some(target);
                    }
                    _ => {}
                }
            }
            Some(cmd) = recv_bridge(bridge) => {
                handle_active_bridge_command(cmd, queue, broker, turn.id).await;
            }
        }
    };
    match outcome {
        Ok(outcome) => queue.finish(turn.id, outcome).await,
        Err(error) => {
            let _ = queue.finish(turn.id, TurnOutcome::Failed).await;
            Err(error)
        }
    }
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

async fn perform_switch(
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

async fn open_bridge(
    session: &Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    context: &TerminalSessionContext<'_>,
) -> Option<LiveBridge> {
    let host_origin = context.bridge_host.clone()?;
    let bearer_token = context.bridge_token.clone()?;
    let registration = BridgeRegistration {
        host_origin,
        bearer_token,
        logical_session_id,
        title: format!("TUI {}", context.current_harness),
        harness: context.current_harness.clone(),
        cwd: context.local_cwd.display().to_string(),
        controls: session.controls().clone(),
    };
    start_bridge(registration, (*store).clone()).await.ok()
}

async fn recv_bridge(bridge: &mut Option<LiveBridge>) -> Option<BridgeCommand> {
    match bridge {
        Some(active) => active.commands.recv().await,
        None => std::future::pending().await,
    }
}

#[allow(clippy::too_many_arguments)]
async fn handle_bridge_command(
    cmd: BridgeCommand,
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    queue: &TurnQueue,
    broker: &mut DecisionBroker,
    context: &mut TerminalSessionContext<'_>,
    state: &mut TuiState,
) {
    match cmd.message {
        BridgeServerMessage::SubmitPrompt { request_id, text } => match queue.submit(text).await {
            Ok(turn_id) => {
                reply_bridge(&cmd.reply, request_id, true, json!({"turn_id": turn_id})).await
            }
            Err(error) => {
                reply_bridge(
                    &cmd.reply,
                    request_id,
                    false,
                    error_payload(&error.to_string()),
                )
                .await
            }
        },
        BridgeServerMessage::CancelTurn {
            request_id,
            turn_id,
        } => {
            let requested = queue.cancel_active(turn_id).await.unwrap_or(false);
            reply_bridge(
                &cmd.reply,
                request_id,
                true,
                json!({"requested": requested}),
            )
            .await;
        }
        BridgeServerMessage::ResolvePermission {
            request_id,
            decision_id,
            decision,
        } => match broker.resolve(decision_id, decision).await {
            Ok(status) => {
                reply_bridge(&cmd.reply, request_id, true, json!({"status": status})).await
            }
            Err(error) => {
                reply_bridge(
                    &cmd.reply,
                    request_id,
                    false,
                    error_payload(&error.to_string()),
                )
                .await
            }
        },
        BridgeServerMessage::ResolveForm {
            request_id,
            decision_id,
            decision,
        } => match broker.resolve_form(decision_id, decision).await {
            Ok(status) => {
                reply_bridge(&cmd.reply, request_id, true, json!({"status": status})).await
            }
            Err(error) => {
                reply_bridge(
                    &cmd.reply,
                    request_id,
                    false,
                    error_payload(&error.to_string()),
                )
                .await
            }
        },
        BridgeServerMessage::SwitchHarness {
            request_id,
            harness,
        } => {
            perform_switch(
                session,
                store,
                logical_session_id,
                context,
                &harness,
                broker,
                state,
            )
            .await;
            let ok = state.harness == harness;
            reply_bridge(
                &cmd.reply,
                request_id,
                ok,
                json!({"harness": state.harness}),
            )
            .await;
        }
        BridgeServerMessage::SetModel {
            request_id,
            model_id,
        } => match session.set_model(&model_id).await {
            Ok(()) => {
                state.controls = session.controls().clone();
                reply_bridge(&cmd.reply, request_id, true, json!({"model": model_id})).await;
            }
            Err(error) => {
                reply_bridge(
                    &cmd.reply,
                    request_id,
                    false,
                    error_payload(&error.to_string()),
                )
                .await
            }
        },
        BridgeServerMessage::Registered { .. } | BridgeServerMessage::Close => {}
    }
}

async fn handle_active_bridge_command(
    cmd: BridgeCommand,
    queue: &TurnQueue,
    broker: &DecisionBroker,
    active_turn_id: Uuid,
) {
    match cmd.message {
        BridgeServerMessage::SubmitPrompt { request_id, text } => match queue.submit(text).await {
            Ok(turn_id) => {
                reply_bridge(&cmd.reply, request_id, true, json!({"turn_id": turn_id})).await
            }
            Err(error) => {
                reply_bridge(
                    &cmd.reply,
                    request_id,
                    false,
                    error_payload(&error.to_string()),
                )
                .await
            }
        },
        BridgeServerMessage::CancelTurn {
            request_id,
            turn_id,
        } => {
            let requested = if turn_id == active_turn_id {
                queue.cancel_active(turn_id).await.unwrap_or(false)
            } else {
                false
            };
            reply_bridge(
                &cmd.reply,
                request_id,
                true,
                json!({"requested": requested}),
            )
            .await;
        }
        BridgeServerMessage::ResolvePermission {
            request_id,
            decision_id,
            decision,
        } => match broker.resolve(decision_id, decision).await {
            Ok(status) => {
                reply_bridge(&cmd.reply, request_id, true, json!({"status": status})).await
            }
            Err(error) => {
                reply_bridge(
                    &cmd.reply,
                    request_id,
                    false,
                    error_payload(&error.to_string()),
                )
                .await
            }
        },
        BridgeServerMessage::ResolveForm {
            request_id,
            decision_id,
            decision,
        } => match broker.resolve_form(decision_id, decision).await {
            Ok(status) => {
                reply_bridge(&cmd.reply, request_id, true, json!({"status": status})).await
            }
            Err(error) => {
                reply_bridge(
                    &cmd.reply,
                    request_id,
                    false,
                    error_payload(&error.to_string()),
                )
                .await
            }
        },
        BridgeServerMessage::SwitchHarness { request_id, .. }
        | BridgeServerMessage::SetModel { request_id, .. } => {
            reply_bridge(
                &cmd.reply,
                request_id,
                false,
                error_payload("turn is active"),
            )
            .await;
        }
        BridgeServerMessage::Registered { .. } | BridgeServerMessage::Close => {}
    }
}

async fn refresh_events(store: &LocalEventStore, logical_session_id: Uuid, state: &mut TuiState) {
    if let Ok(events) = store.replay(logical_session_id, state.last_seq).await {
        for event in &events {
            state.apply_event(event);
        }
    }
}

async fn poll_login(attempt: &mut Option<HarnessLoginAttempt>, state: &mut TuiState) {
    let Some(active) = attempt.as_ref() else {
        return;
    };
    let status = active.status().await;
    if let Some(Overlay::Login {
        status: ref mut shown,
        ..
    }) = state.overlay
    {
        *shown = status;
    }
}
