use std::io::Write;

use acpc_core::approvals::DecisionBroker;
use acpc_core::handoff::{HandoffSource, prepare_switch};
use acpc_core::registry::Harness;
use acpc_core::registry_file::load_registry;
use acpc_core::{LocalEventStore, Session};
use serde_json::Value;
use uuid::Uuid;

use crate::terminal_input::TerminalInput;
use crate::terminal_session::TerminalSessionContext;
use crate::{session_output, terminal_approvals};

pub async fn run(
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    prompt: Option<String>,
    context: &mut TerminalSessionContext<'_>,
) -> anyhow::Result<()> {
    if let Some(prompt) = prompt {
        return session_output::prompt(
            session,
            store,
            logical_session_id,
            &prompt,
            display_update,
            None,
        )
        .await;
    }

    let mut lines = TerminalInput::new()?;
    let mut broker = DecisionBroker::new((*store).clone(), logical_session_id);
    while let Some(line) = lines.next_line().await? {
        if line == "/quit" {
            break;
        }
        if line.is_empty() {
            continue;
        }
        if let Some(next) = line.strip_prefix("/switch ") {
            let next = next.trim();
            if next.is_empty()
                || next == context.current_harness.as_str()
                || next.chars().any(char::is_control)
            {
                eprintln!("Switch failed: invalid harness");
                continue;
            }
            let registry = match load_registry(context.registry_path).await {
                Ok(registry) => registry,
                Err(error) => {
                    eprintln!("Switch failed: {error}");
                    continue;
                }
            };
            match prepare_switch(
                store,
                logical_session_id,
                &registry,
                context.local_cwd,
                HandoffSource {
                    harness_id: context.current_harness.as_str(),
                    is_local: context.current_is_local,
                },
                next,
            )
            .await
            {
                Ok(target) => {
                    let old = std::mem::replace(session, target);
                    old.shutdown().await;
                    *context.current_harness = next.to_owned();
                    context.current_is_local =
                        matches!(registry.harness(next), Ok(Harness::Stdio { .. }));
                    broker = DecisionBroker::new((*store).clone(), logical_session_id);
                    eprintln!("Harness: {next}");
                }
                Err(error) => eprintln!("Switch failed: {error}"),
            }
            continue;
        }
        terminal_approvals::prompt_interactive(
            session,
            store,
            logical_session_id,
            &line,
            &mut lines,
            &broker,
            display_update,
        )
        .await?;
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
