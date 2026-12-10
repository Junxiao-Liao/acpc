use std::io;

use acpc_core::approvals::DecisionBroker;
use acpc_core::orchestration::{OrchestrationConfig, OrchestrationSession};
use acpc_core::turn_queue::{QueuedTurn, TurnOutcome, TurnQueue};
use acpc_core::{LocalEventStore, Session};
use acpc_protocol::events::Event;
use crossterm::event::KeyEvent;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use tokio::sync::{mpsc, watch};
use uuid::Uuid;

use crate::remote_bridge::LiveBridge;
use crate::terminal_session::TerminalSessionContext;
use crate::tui_app::bridge::{handle_active_command, recv_bridge};
use crate::tui_app::input::{UiAction, handle_key};
use crate::tui_app::state::TuiState;
use crate::tui_app::{refresh_events, render};

pub(super) struct TurnRunContext<'a> {
    pub terminal: &'a mut Terminal<CrosstermBackend<io::Stdout>>,
    pub session: &'a mut Session,
    pub store: &'a LocalEventStore,
    pub store_watch: &'a mut watch::Receiver<()>,
    pub logical_session_id: Uuid,
    pub queue: &'a TurnQueue,
    pub broker: &'a DecisionBroker,
    pub orchestration: Option<(&'a str, Option<&'a str>)>,
    pub orch_session: &'a mut OrchestrationSession,
    pub context: &'a TerminalSessionContext<'a>,
    pub key_rx: &'a mut mpsc::Receiver<KeyEvent>,
    pub bridge: &'a mut Option<LiveBridge>,
    pub state: &'a mut TuiState,
    pub quitting: &'a mut bool,
    pub deferred_switch: &'a mut Option<String>,
}

pub(super) async fn run_turn(turn: &QueuedTurn, ctx: TurnRunContext<'_>) -> anyhow::Result<()> {
    let TurnRunContext {
        terminal,
        session,
        store,
        store_watch,
        logical_session_id,
        queue,
        broker,
        orchestration,
        orch_session,
        context,
        key_rx,
        bridge,
        state,
        quitting,
        deferred_switch,
    } = ctx;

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
                changed = store_watch.changed() => {
                    if changed.is_ok() {
                        refresh_events(store, logical_session_id, state).await;
                        let _ = terminal.draw(|frame| render::draw(frame, state));
                    }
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
                    let _ = terminal.draw(|frame| render::draw(frame, state));
                }
            }
        };
        let final_outcome = if outcome.is_ok() {
            TurnOutcome::Finished
        } else {
            TurnOutcome::Failed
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
            changed = store_watch.changed() => {
                if changed.is_ok() {
                    refresh_events(store, logical_session_id, state).await;
                    let _ = terminal.draw(|frame| render::draw(frame, state));
                }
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
                let _ = terminal.draw(|frame| render::draw(frame, state));
            }
            Some(cmd) = recv_bridge(bridge) => {
                handle_active_command(cmd, queue, broker, turn.id).await;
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
