use std::io::Write;

use acpc_core::Session;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, BufReader};

pub async fn run(session: &mut Session, prompt: Option<String>) -> anyhow::Result<()> {
    if let Some(prompt) = prompt {
        session.prompt(&prompt, display_update).await?;
        return Ok(());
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
        session.prompt(&line, display_update).await?;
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
