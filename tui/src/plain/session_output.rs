use acpc_core::approvals::DecisionBroker;
use acpc_core::turn_queue::{QueuedTurn, TurnOutcome, TurnQueue};
use acpc_core::{LocalEventStore, Session};
use acpc_protocol::events::Event;
use rust_i18n::t;
use serde_json::Value;
use uuid::Uuid;

use crate::strings::cli;

pub(crate) async fn prompt(
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    text: &str,
    mut display_update: impl FnMut(Value),
    broker: Option<&DecisionBroker>,
) -> anyhow::Result<()> {
    store
        .append(
            logical_session_id,
            Event::PromptSubmitted {
                text: text.to_owned(),
                turn_id: None,
                source_turn_id: None,
                steered: false,
            },
        )
        .await?;
    let cancellation = tokio_util::sync::CancellationToken::new();
    let _posture_supervisor = broker.map(|broker| {
        crate::orchestration_output::spawn_posture_supervisor(broker, cancellation.clone())
    });
    let outcome = session
        .prompt_controlled(
            text,
            broker,
            cancellation,
            async |update| -> anyhow::Result<()> {
                record_update(store, logical_session_id, update, &mut display_update).await
            },
        )
        .await;
    let result = outcome.and_then(|outcome| match outcome {
        TurnOutcome::Finished => Ok(()),
        TurnOutcome::Cancelled => Err(anyhow::anyhow!(t!(cli::PLAIN_PROMPT_CANCELLED).to_string())),
        TurnOutcome::Failed => Err(anyhow::anyhow!(t!(cli::PLAIN_PROMPT_FAILED).to_string())),
    });
    let recorded = match &result {
        Ok(()) => {
            store
                .append(logical_session_id, Event::PromptFinished { turn_id: None })
                .await
        }
        Err(error) => {
            store
                .append(
                    logical_session_id,
                    Event::PromptFailed {
                        turn_id: None,
                        reason: Some(error.to_string()),
                    },
                )
                .await
        }
    };
    recorded?;
    result
}

pub(crate) async fn queued_prompt(
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    turn: &QueuedTurn,
    queue: &TurnQueue,
    broker: &DecisionBroker,
    mut display_update: impl FnMut(Value),
) -> anyhow::Result<()> {
    let prompt_cancellation = turn.cancellation.child_token();
    let write_cancellation = prompt_cancellation.clone();
    let result = session
        .prompt_controlled(
            &turn.text,
            Some(broker),
            prompt_cancellation,
            async |update| -> anyhow::Result<()> {
                match record_update(store, logical_session_id, update, &mut display_update).await {
                    Ok(()) => Ok(()),
                    Err(error) => {
                        write_cancellation.cancel();
                        Err(error)
                    }
                }
            },
        )
        .await;
    match result {
        Ok(outcome) => {
            queue.finish(turn.id, outcome).await?;
            Ok(())
        }
        Err(error) => {
            let _ = queue.finish(turn.id, TurnOutcome::Failed).await;
            Err(error)
        }
    }
}

async fn record_update(
    store: &LocalEventStore,
    logical_session_id: Uuid,
    update: Value,
    display_update: &mut impl FnMut(Value),
) -> anyhow::Result<()> {
    store
        .append(
            logical_session_id,
            Event::AgentUpdate {
                update: update.clone(),
            },
        )
        .await?;
    display_update(update);
    Ok(())
}
