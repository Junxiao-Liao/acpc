use std::io::Write;

use acpc_core::{LocalEventStore, Session};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, BufReader};
use uuid::Uuid;

use crate::session_output;

pub async fn run(
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    prompt: Option<String>,
) -> anyhow::Result<()> {
    if let Some(prompt) = prompt {
        return session_output::prompt(session, store, logical_session_id, &prompt, display_update)
            .await;
    }

    let stdin = tokio::io::stdin();
    let mut lines = BufReader::new(stdin).lines();
    while let Some(line) = lines.next_line().await? {
        if line == "/quit" {
            break;
        }
        if line.is_empty() {
            continue;
        }
        session_output::prompt(session, store, logical_session_id, &line, display_update).await?;
    }
    Ok(())
}

fn display_update(update: Value) {
    if update.get("sessionUpdate").and_then(Value::as_str) != Some("agent_message_chunk") {
        return;
    }
    let Some(text) = update
        .get("content")
        .and_then(|content| content.get("text"))
        .and_then(Value::as_str)
    else {
        return;
    };
    let sanitized: String = text
        .chars()
        .filter(|character| !character.is_control() || *character == '\t' || *character == '\n')
        .collect();
    print!("{sanitized}");
    let _ = std::io::stdout().flush();
}
