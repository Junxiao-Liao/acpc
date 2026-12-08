use acpc_core::approvals::DecisionBroker;
use acpc_core::{LocalEventStore, Session};
use acpc_protocol::events::Event;
use serde_json::Value;
use uuid::Uuid;

pub async fn prompt(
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
            },
        )
        .await?;
    let result = session
        .prompt_with_decisions(text, broker, async |update| -> anyhow::Result<()> {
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
        })
        .await;
    let recorded = if result.is_ok() {
        store
            .append(logical_session_id, Event::PromptFinished)
            .await
    } else {
        store.append(logical_session_id, Event::PromptFailed).await
    };
    recorded?;
    result
}
