use std::sync::atomic::{AtomicBool, Ordering};

use acpc_core::Session;
use acpc_core::orchestration::{
    OrchestrationConfig, OrchestrationSession, OrchestrationUpdate, TurnRequest,
};
use acpc_core::turn_queue::{QueuedTurn, TurnOutcome, TurnQueue};
use acpc_protocol::events::Event;

use super::approvals::{TurnChannels, TurnInput, drive_queued_turn};
use super::orchestration_output::{WorkerOutput, is_lead_update};
use crate::terminal_text::TerminalText;

pub(super) struct OrchestratedTurn<'a> {
    pub session: &'a mut Session,
    pub orch_session: &'a mut OrchestrationSession,
    pub config: OrchestrationConfig<'a>,
    pub turn: &'a QueuedTurn,
    pub swarm: bool,
    pub input: TurnInput<'a>,
    pub detail_full: &'a AtomicBool,
}

impl OrchestratedTurn<'_> {
    pub(super) async fn run(self, channels: TurnChannels<'_>) -> anyhow::Result<()> {
        let Self {
            session,
            orch_session,
            config,
            turn,
            swarm,
            input,
            detail_full,
        } = self;
        let root_scope = input.logical_session_id.to_string();
        let mut display = TurnDisplay {
            input,
            root_scope: &root_scope,
            detail_full,
            text: TerminalText::default(),
            workers: WorkerOutput::default(),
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
                    swarm,
                },
                async |event| display.record_and_show(event).await,
            ))
            .await;
            let result = result.and(input.store.finish_updates(input.logical_session_id).await);
            turn_failed = result.is_err();
            finish_turn(input.queue, turn, result).await
        };
        let result = Box::pin(drive_queued_turn(prompt, turn, channels, input)).await;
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
    input: TurnInput<'a>,
    root_scope: &'a str,
    detail_full: &'a AtomicBool,
    text: TerminalText,
    workers: WorkerOutput,
}

impl TurnDisplay<'_> {
    async fn record_and_show(&mut self, event: OrchestrationUpdate) -> anyhow::Result<()> {
        self.input
            .store
            .enqueue_update(
                self.input.logical_session_id,
                Event::OrchestrationUpdate {
                    session_id: event.session_id.clone(),
                    update: event.update.clone(),
                },
            )
            .await?;
        let lead_scoped = is_lead_update(&event, self.root_scope);
        let full = self.detail_full.load(Ordering::Relaxed);
        self.workers.show(&event, lead_scoped, full);
        if lead_scoped {
            self.input.follow_controls(&event.update).await;
            self.text.show(&event.update)?;
        }
        Ok(())
    }
}
