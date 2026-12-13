use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use acpc_core::LocalEventStore;
use acpc_core::approvals::DecisionBroker;
use acpc_core::orchestration::OrchestrationConfig;
use acpc_core::turn_queue::{QueuedTurn, TurnOutcome, TurnQueue};
use acpc_protocol::events::Event;
use crossterm::event::Event as TermEvent;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use tokio::sync::{mpsc, watch};

use crate::remote_bridge::LiveBridge;
use crate::tui_app::bridge::{handle_active_command, recv_bridge};
use crate::tui_app::drain_and_coalesce_events;
use crate::tui_app::input::{UiAction, handle_key, handle_paste};
use crate::tui_app::pointer::{PointerState, handle_mouse};
use crate::tui_app::render;
use crate::tui_app::session_ops::{ActiveSession, open_pending_form_from_broker, refresh_events};
use crate::tui_app::state::{RenderMetrics, TuiState};

const MIN_STREAM_FRAME_GAP: Duration = Duration::from_millis(25);

pub(super) struct TurnRunContext<'a> {
    pub terminal: &'a mut Terminal<CrosstermBackend<io::Stdout>>,
    pub active: &'a mut ActiveSession,
    pub store: &'a LocalEventStore,
    pub store_watch: &'a mut watch::Receiver<()>,
    pub local_cwd: &'a Path,
    pub event_rx: &'a mut mpsc::Receiver<TermEvent>,
    pub bridge: &'a mut Option<LiveBridge>,
    pub state: &'a mut TuiState,
    pub pointer: &'a mut PointerState,
    pub last_metrics: &'a mut RenderMetrics,
    pub quitting: &'a mut bool,
    pub deferred_switch: &'a mut Option<String>,
    pub toggle_copy_mode: &'a mut bool,
}

pub(super) async fn run_turn(turn: &QueuedTurn, ctx: TurnRunContext<'_>) -> anyhow::Result<()> {
    let TurnRunContext {
        terminal,
        active,
        store,
        store_watch,
        local_cwd,
        event_rx,
        bridge,
        state,
        pointer,
        last_metrics,
        quitting,
        deferred_switch,
        toggle_copy_mode,
    } = ctx;

    let mut ticker = tokio::time::interval(Duration::from_millis(100));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last_draw = Instant::now() - MIN_STREAM_FRAME_GAP;
    let mut pending_stream_draw = false;

    if let Some(orch) = state.orchestration.clone() {
        let registry = store.load_registry().await?;
        let queue = &active.queue;
        let broker = &active.broker;
        let logical_session_id = active.logical_session_id;
        let prompt = active.orch_session.run_turn_to_store(
            &mut active.session,
            OrchestrationConfig {
                registry: &registry,
                local_cwd,
                middle: orch.middle.as_deref(),
                middle_model: orch.middle_model.as_deref(),
                worker: &orch.worker,
                worker_model: orch.worker_model.as_deref(),
            },
            &turn.text,
            store,
            logical_session_id,
        );
        tokio::pin!(prompt);
        let outcome = loop {
            tokio::select! {
                result = &mut prompt => break result,
                _ = ticker.tick() => {
                    state.tick = state.tick.wrapping_add(1);
                    state.prune_expired_toast();
                    pending_stream_draw = false;
                    draw_into_metrics(terminal, state, last_metrics);
                    last_draw = Instant::now();
                }
                changed = store_watch.changed() => {
                    if changed.is_ok() {
                        refresh_events(store, logical_session_id, state).await;
                        if last_draw.elapsed() >= MIN_STREAM_FRAME_GAP {
                            pending_stream_draw = false;
                            draw_into_metrics(terminal, state, last_metrics);
                            last_draw = Instant::now();
                        } else {
                            pending_stream_draw = true;
                        }
                    }
                }
                Some(first_ev) = event_rx.recv() => {
                    let batch = drain_and_coalesce_events(first_ev, event_rx);
                    let mut redraw = pending_stream_draw;
                    for ev in batch {
                        if handle_active_term_event(
                            ev,
                            queue,
                            broker,
                            turn,
                            state,
                            pointer,
                            last_metrics,
                            quitting,
                            deferred_switch,
                            toggle_copy_mode,
                        )
                        .await
                        {
                            redraw = true;
                        }
                        if *quitting {
                            break;
                        }
                    }
                    if *quitting {
                        return Ok(());
                    }
                    if redraw {
                        pending_stream_draw = false;
                        draw_into_metrics(terminal, state, last_metrics);
                        last_draw = Instant::now();
                    }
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
    let logical_session_id = active.logical_session_id;
    let queue = &active.queue;
    let broker = &active.broker;
    let prompt = active.session.prompt_controlled(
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
            _ = ticker.tick() => {
                state.tick = state.tick.wrapping_add(1);
                state.prune_expired_toast();
                pending_stream_draw = false;
                draw_into_metrics(terminal, state, last_metrics);
                last_draw = Instant::now();
            }
            changed = store_watch.changed() => {
                if changed.is_ok() {
                    refresh_events(store, logical_session_id, state).await;
                    if last_draw.elapsed() >= MIN_STREAM_FRAME_GAP {
                        pending_stream_draw = false;
                        draw_into_metrics(terminal, state, last_metrics);
                        last_draw = Instant::now();
                    } else {
                        pending_stream_draw = true;
                    }
                }
            }
            Some(first_ev) = event_rx.recv() => {
                let batch = drain_and_coalesce_events(first_ev, event_rx);
                let mut redraw = pending_stream_draw;
                for ev in batch {
                    if handle_active_term_event(
                        ev,
                        queue,
                        broker,
                        turn,
                        state,
                        pointer,
                        last_metrics,
                        quitting,
                        deferred_switch,
                        toggle_copy_mode,
                    )
                    .await
                    {
                        redraw = true;
                    }
                    if *quitting {
                        break;
                    }
                }
                if *quitting {
                    return Ok(());
                }
                if redraw {
                    pending_stream_draw = false;
                    draw_into_metrics(terminal, state, last_metrics);
                    last_draw = Instant::now();
                }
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

fn draw_into_metrics(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    state: &TuiState,
    last_metrics: &mut RenderMetrics,
) {
    let _ = terminal.draw(|frame| {
        render::draw(frame, state, last_metrics);
    });
}

#[allow(clippy::too_many_arguments)]
async fn handle_active_term_event(
    ev: TermEvent,
    queue: &TurnQueue,
    broker: &DecisionBroker,
    turn: &QueuedTurn,
    state: &mut TuiState,
    pointer: &mut PointerState,
    metrics: &RenderMetrics,
    quitting: &mut bool,
    deferred_switch: &mut Option<String>,
    toggle_copy_mode: &mut bool,
) -> bool {
    let (action, dirty) = match ev {
        TermEvent::Resize(_, _) => (UiAction::None, true),
        TermEvent::Paste(text) => {
            handle_paste(state, &text);
            (UiAction::None, true)
        }
        TermEvent::Mouse(mouse) => handle_mouse(state, mouse, metrics, pointer),
        TermEvent::Key(key) => (handle_key(state, key, metrics), true),
        _ => (UiAction::None, false),
    };
    match action {
        UiAction::Quit => {
            *quitting = true;
            turn.cancellation.cancel();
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
        UiAction::OpenFormOverlay => {
            open_pending_form_from_broker(Some(broker), state).await;
        }
        UiAction::SwitchHarness(target) => {
            state.notice = format!("Switch to {target} deferred until turn finishes.");
            *deferred_switch = Some(target);
        }
        UiAction::ToggleCopyMode => {
            *toggle_copy_mode = true;
        }
        _ => {}
    }
    dirty
}
