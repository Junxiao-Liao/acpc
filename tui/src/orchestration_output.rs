use std::io::Write;

use acpc_core::orchestration::{OrchestrationConfig, orchestrate_turn};
use acpc_core::{LocalEventStore, Session};
use acpc_protocol::events::Event;
use serde_json::Value;
use uuid::Uuid;

use crate::terminal_text::TerminalText;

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
    let root_scope = logical_session_id.to_string();
    let mut terminal_text = TerminalText::default();
    let result = orchestrate_turn(
        session,
        config,
        text,
        &root_scope,
        async |update| -> anyhow::Result<()> {
            let lead_scoped = update
                .update
                .get("tier")
                .and_then(Value::as_str)
                .map(|tier| tier == "lead")
                .unwrap_or(update.session_id == root_scope);
            let rendered = if lead_scoped {
                let text = terminal_text.push(&update.update);
                (!text.is_empty()).then_some(text)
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
    if result.is_ok() {
        recorded?;
    } else {
        let _ = recorded;
    }
    result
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
