use std::io;

use acpc_core::approvals::DecisionBroker;
use acpc_core::handoff::{MessageToSend, prompt_with_owed_context};
use acpc_core::turn_queue::{QueuedTurn, TurnOutcome};
use acpc_core::{LocalEventStore, Session};
use acpc_protocol::events::Event;
use rust_i18n::t;
use serde_json::Value;
use uuid::Uuid;

use super::approvals::TurnInput;
use crate::strings::cli;

pub(crate) async fn prompt(
    session: &mut Session,
    message: MessageToSend<'_>,
    mut display_update: impl FnMut(Value) -> io::Result<()>,
    broker: Option<&DecisionBroker>,
) -> anyhow::Result<()> {
    let MessageToSend {
        store,
        logical_session_id,
        text,
        ..
    } = message;
    let told = Box::pin(prompt_with_owed_context(session, message)).await?;
    store
        .append(
            logical_session_id,
            Event::PromptSubmitted {
                text: text.to_owned(),
                turn_id: None,
                source_turn_id: None,
                steered: false,
                research: None,
            },
        )
        .await?;
    let cancellation = tokio_util::sync::CancellationToken::new();
    let _posture_supervisor = broker.map(|broker| {
        crate::orchestration_output::spawn_posture_supervisor(broker, cancellation.clone())
    });
    let outcome = Box::pin(session.prompt_controlled(
        &told,
        broker,
        cancellation,
        async |update| -> anyhow::Result<()> {
            record_update(store, logical_session_id, update, &mut display_update).await
        },
    ))
    .await;
    let _limit = store.give_up_waiting_soon();
    let recorded = store.finish_updates(logical_session_id).await;
    let result = outcome.and_then(|outcome| match outcome {
        TurnOutcome::Finished => recorded,
        TurnOutcome::Cancelled => Err(anyhow::anyhow!(t!(cli::PLAIN_PROMPT_CANCELLED).to_string())),
        TurnOutcome::Failed => Err(anyhow::anyhow!(t!(cli::PLAIN_PROMPT_FAILED).to_string())),
    });
    record_prompt_outcome(store, logical_session_id, &result).await?;
    result
}

pub(super) async fn record_prompt_outcome(
    store: &LocalEventStore,
    logical_session_id: Uuid,
    result: &anyhow::Result<()>,
) -> anyhow::Result<()> {
    let event = match result {
        Ok(()) => Event::PromptFinished { turn_id: None },
        Err(error) => Event::PromptFailed {
            turn_id: None,
            reason: Some(error.to_string()),
        },
    };
    store.append(logical_session_id, event).await?;
    Ok(())
}

pub(crate) async fn queued_prompt(
    session: &mut Session,
    turn: &QueuedTurn,
    input: TurnInput<'_>,
    mut display_update: impl FnMut(Value) -> io::Result<()>,
) -> anyhow::Result<()> {
    let prompt_cancellation = turn.cancellation.child_token();
    let write_cancellation = prompt_cancellation.clone();
    let result = Box::pin(session.prompt_controlled(
        &turn.text,
        Some(input.broker),
        prompt_cancellation,
        async |update| -> anyhow::Result<()> {
            input.follow_controls(&update).await;
            let recorded = record_update(
                input.store,
                input.logical_session_id,
                update,
                &mut display_update,
            )
            .await;
            if recorded.is_err() {
                write_cancellation.cancel();
            }
            recorded
        },
    ))
    .await;
    let recorded = input.store.finish_updates(input.logical_session_id).await;
    match result.and_then(|outcome| recorded.map(|()| outcome)) {
        Ok(outcome) => {
            input.queue.finish(turn.id, outcome).await?;
            Ok(())
        }
        Err(error) => {
            let reason = Some(format!("{error:#}"));
            let _ = input
                .queue
                .finish_with_reason(turn.id, TurnOutcome::Failed, reason)
                .await;
            Err(error)
        }
    }
}

async fn record_update(
    store: &LocalEventStore,
    logical_session_id: Uuid,
    update: Value,
    display_update: &mut impl FnMut(Value) -> io::Result<()>,
) -> anyhow::Result<()> {
    store
        .enqueue_update(
            logical_session_id,
            Event::AgentUpdate {
                update: update.clone(),
            },
        )
        .await?;
    display_update(update)?;
    Ok(())
}
