use std::sync::atomic::{AtomicBool, Ordering};

use acpc_core::orchestration::{
    OrchestrationConfig, OrchestrationSession, OrchestrationUpdate, TurnRequest,
};
use acpc_core::turn_queue::{QueuedTurn, TurnOutcome, TurnQueue};
use acpc_core::{LocalEventStore, Session};
use acpc_protocol::events::Event;
use uuid::Uuid;

use super::approvals::{TurnInput, drive_queued_turn};
use super::orchestration_output::{
    PlainWorkerTracker, is_lead_update, stream_text, worker_text_line,
};
use super::terminal::display_text;
use crate::cli::terminal_output::{write_stderr_line, write_stderr_text};
use crate::terminal_input::TerminalInput;
use crate::terminal_text::TerminalText;

pub(super) struct OrchestratedTurn<'a> {
    pub session: &'a mut Session,
    pub orch_session: &'a mut OrchestrationSession,
    pub config: OrchestrationConfig<'a>,
    pub turn: &'a QueuedTurn,
    pub input: TurnInput<'a>,
    pub workers: &'a PlainWorkerTracker,
    pub detail_full: &'a AtomicBool,
}

impl OrchestratedTurn<'_> {
    pub(super) async fn run(
        self,
        lines: &mut TerminalInput,
        input_locked: bool,
    ) -> anyhow::Result<Option<String>> {
        let Self {
            session,
            orch_session,
            config,
            turn,
            input,
            workers,
            detail_full,
        } = self;
        let root_scope = input.logical_session_id.to_string();
        let mut display = TurnDisplay {
            store: input.store,
            logical_session_id: input.logical_session_id,
            root_scope: &root_scope,
            workers,
            detail_full,
            text: TerminalText::default(),
        };
        let mut turn_failed = false;
        let prompt = async {
            let result = Box::pin(orch_session.run_turn(
                session,
                TurnRequest {
                    config,
                    text: &turn.text,
                    root_scope: &root_scope,
                    broker: Some(input.broker.clone()),
                    cancellation: turn.cancellation.clone(),
                },
                async |event| display.record_and_show(event).await,
            ))
            .await;
            turn_failed = result.is_err();
            finish_turn(input.queue, turn, result).await
        };
        let result = Box::pin(drive_queued_turn(prompt, turn, lines, input, input_locked)).await;
        if turn_failed {
            let old = std::mem::take(orch_session);
            old.shutdown().await;
        }
        result
    }
}

async fn finish_turn(
    queue: &TurnQueue,
    turn: &QueuedTurn,
    result: anyhow::Result<()>,
) -> anyhow::Result<()> {
    match result {
        Ok(()) => queue.finish(turn.id, TurnOutcome::Finished).await,
        Err(_) if turn.cancellation.is_cancelled() => {
            queue.finish(turn.id, TurnOutcome::Cancelled).await
        }
        Err(error) => {
            let _ = queue.finish(turn.id, TurnOutcome::Failed).await;
            Err(error)
        }
    }
}

struct TurnDisplay<'a> {
    store: &'a LocalEventStore,
    logical_session_id: Uuid,
    root_scope: &'a str,
    workers: &'a PlainWorkerTracker,
    detail_full: &'a AtomicBool,
    text: TerminalText,
}

impl TurnDisplay<'_> {
    async fn record_and_show(&mut self, event: OrchestrationUpdate) -> anyhow::Result<()> {
        self.store
            .append(
                self.logical_session_id,
                Event::OrchestrationUpdate {
                    session_id: event.session_id.clone(),
                    update: event.update.clone(),
                },
            )
            .await?;
        if let Some(card) = self.workers.note(&event.update) {
            write_stderr_line(card);
        }
        if is_lead_update(&event, self.root_scope) {
            display_text(&self.text.push(&event.update))?;
        } else if self.detail_full.load(Ordering::Relaxed)
            && let Some(chunk) = stream_text(&event.update)
        {
            write_stderr_text(worker_text_line(&event.session_id, &chunk));
        }
        Ok(())
    }
}
