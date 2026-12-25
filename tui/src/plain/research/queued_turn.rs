use acpc_core::research::{
    ResearchCommand, ResearchTurn, research_delegation, research_lead, run_research, turn_outcome,
};
use acpc_core::turn_queue::{QueuedTurn, TurnQueue};
use acpc_core::{LocalEventStore, Session};
use acpc_protocol::events::{Event, SessionEvent};
use acpc_protocol::orchestration::ResearchRequest;
use rust_i18n::t;
use tokio::sync::broadcast::{Receiver, error::RecvError};
use uuid::Uuid;

use super::display::{ResearchDisplay, shown_report};
use crate::cli::terminal_output::write_stderr_line;
use crate::plain::approvals::{RequestsAfterTurn, TurnChannels, TurnInput, drive_queued_turn};
use crate::strings::{cli, research as strings};
use crate::terminal_session::TerminalSessionContext;
use crate::terminal_text::visible_text;

pub(in crate::plain) async fn queue_research(
    store: &LocalEventStore,
    logical_session_id: Uuid,
    queue: &TurnQueue,
    command: ResearchCommand,
) {
    let queued = match command.request(store, logical_session_id).await {
        Ok(Some((request, question))) => queue.submit_prompt(question, Some(request)).await,
        Ok(None) => return write_stderr_line(t!(strings::USAGE)),
        Err(error) => Err(error),
    };
    match queued {
        Ok(_) => write_stderr_line(t!(cli::PLAIN_PROMPT_QUEUED)),
        Err(error) => write_stderr_line(t!(cli::PLAIN_PROMPT_NOT_QUEUED, error = error)),
    }
}

pub(in crate::plain) struct QueuedResearch<'a> {
    pub session: &'a Session,
    pub context: &'a TerminalSessionContext,
    pub turn: &'a QueuedTurn,
    pub request: &'a ResearchRequest,
    pub input: TurnInput<'a>,
}

impl QueuedResearch<'_> {
    pub(in crate::plain) async fn run(
        self,
        channels: TurnChannels<'_>,
    ) -> anyhow::Result<RequestsAfterTurn> {
        let (turn, input) = (self.turn, self.input);
        let events = input.queue.subscribe();
        let research = async {
            tokio::select! {
                result = self.research() => result,
                never = announce_added_text(events) => match never {},
            }
        };
        Box::pin(drive_queued_turn(research, turn, channels, input)).await
    }

    async fn research(&self) -> anyhow::Result<()> {
        let TurnInput {
            store,
            logical_session_id,
            queue,
            broker,
            ..
        } = self.input;
        let registry = store.load_registry().await?;
        let lead = research_lead(self.session, &self.context.current_harness);
        let mut display = ResearchDisplay::default();
        let result = Box::pin(run_research(
            ResearchTurn {
                registry: &registry,
                store,
                local_cwd: &self.context.local_cwd,
                logical_session_id,
                turn_id: self.turn.id,
                request: self.request,
                question: &self.turn.text,
                delegation: research_delegation(&lead, self.context.orchestration.as_ref()),
                lead,
                broker: Some(broker.clone()),
                approval_mode: self.session.mode_in_effect(),
                cancellation: self.turn.cancellation.clone(),
                queue: Some(queue),
            },
            async |event| -> anyhow::Result<()> {
                display
                    .lines(&event)
                    .into_iter()
                    .for_each(write_stderr_line);
                store.append(logical_session_id, event).await?;
                Ok(())
            },
        ))
        .await;
        let (outcome, reason) = turn_outcome(&result);
        let recorded = queue
            .finish_with_reason(self.turn.id, outcome, reason)
            .await;
        match result {
            Ok(end) => {
                if let Some(reason) = shown_report(end)? {
                    write_stderr_line(visible_text(&reason));
                }
            }
            Err(error) => write_stderr_line(visible_text(&format!("{error:#}"))),
        }
        recorded
    }
}

async fn announce_added_text(mut events: Receiver<SessionEvent>) -> std::convert::Infallible {
    loop {
        match events.recv().await {
            Ok(SessionEvent {
                event: Event::PromptSubmitted { steered: true, .. },
                ..
            }) => write_stderr_line(t!(strings::TEXT_ADDED)),
            Ok(_) | Err(RecvError::Lagged(_)) => {}
            Err(RecvError::Closed) => std::future::pending().await,
        }
    }
}
