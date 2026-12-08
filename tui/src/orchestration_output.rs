use std::io::Write;

use acpc_core::orchestration::{OrchestrationConfig, orchestrate_turn};
use acpc_core::{LocalEventStore, Session};
use acpc_protocol::events::Event;
use serde_json::Value;
use uuid::Uuid;

pub async fn prompt(
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    text: &str,
    config: OrchestrationConfig<'_>,
) -> anyhow::Result<()> {
    store
        .append(
            logical_session_id,
            Event::PromptSubmitted {
                text: text.to_owned(),
                turn_id: None,
            },
        )
        .await?;
    let root_scope = session.native_id.clone();
    let result = orchestrate_turn(
        session,
        config,
        text,
        async |update| -> anyhow::Result<()> {
            let rendered = if update.session_id == root_scope {
                final_text(&update.update)
            } else {
                None
            };
            let card = subagent_card(&update.update);
            store
                .append(
                    logical_session_id,
                    Event::OrchestrationUpdate {
                        session_id: update.session_id,
                        update: update.update,
                    },
                )
                .await?;
            if let Some(card) = card {
                eprintln!("{card}");
            }
            if let Some(text) = rendered {
                print!("{text}");
                let _ = std::io::stdout().flush();
            }
            Ok(())
        },
    )
    .await;
    let recorded = if result.is_ok() {
        store
            .append(logical_session_id, Event::PromptFinished { turn_id: None })
            .await
    } else {
        store
            .append(logical_session_id, Event::PromptFailed { turn_id: None })
            .await
    };
    if result.is_ok() {
        recorded?;
    }
    result
}

fn final_text(update: &Value) -> Option<String> {
    if update.get("sessionUpdate").and_then(Value::as_str) != Some("agent_message_chunk") {
        return None;
    }
    let content = update.get("content")?;
    if content.get("type").and_then(Value::as_str) != Some("text") {
        return None;
    }
    let text = content.get("text").and_then(Value::as_str)?;
    Some(
        text.chars()
            .filter(|character| !character.is_control() || *character == '\t' || *character == '\n')
            .collect(),
    )
}

fn subagent_card(update: &Value) -> Option<String> {
    if update.get("sessionUpdate").and_then(Value::as_str) != Some("subagent_update") {
        return None;
    }
    let title = update.get("title").and_then(Value::as_str)?;
    let snapshot = update.get("state")?;
    let state = snapshot.get("state").and_then(Value::as_str)?;
    let stop_reason = snapshot
        .get("stopReason")
        .and_then(Value::as_str)
        .map(|reason| format!(" ({reason})"))
        .unwrap_or_default();
    Some(format!("Subagent {title}: {state}{stop_reason}"))
}
