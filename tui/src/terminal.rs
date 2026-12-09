use std::io::Write;

use acpc_core::approvals::DecisionBroker;
use acpc_core::handoff::{HandoffSource, prepare_switch};
use acpc_core::orchestration::OrchestrationConfig;
use acpc_core::registry::Harness;
use acpc_core::turn_queue::TurnQueue;
use acpc_core::{LocalEventStore, Session};
use serde_json::Value;
use uuid::Uuid;

use crate::terminal_input::TerminalInput;
use crate::terminal_session::TerminalSessionContext;
use crate::{orchestration_output, session_output, terminal_approvals};

pub async fn run(
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    prompt: Option<String>,
    orchestration: Option<(&str, Option<&str>)>,
    context: &mut TerminalSessionContext<'_>,
) -> anyhow::Result<()> {
    if let Some(prompt) = prompt {
        if let Some((worker, middle)) = orchestration {
            let registry = context.registry.snapshot().await;
            return orchestration_output::prompt(
                session,
                store,
                logical_session_id,
                &prompt,
                OrchestrationConfig {
                    registry: registry.as_ref(),
                    local_cwd: context.local_cwd,
                    middle,
                    worker,
                },
            )
            .await;
        }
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
    let queue = TurnQueue::new((*store).clone(), logical_session_id);
    let mut deferred = None::<String>;
    loop {
        if let Some(turn) = queue.begin_next().await? {
            let result = terminal_approvals::run_queued_turn(
                session,
                &turn,
                &mut lines,
                terminal_approvals::TurnInput {
                    store,
                    logical_session_id,
                    queue: &queue,
                    broker: &broker,
                },
                deferred.is_some(),
                display_update,
            )
            .await;
            match result {
                Ok(command) => {
                    if let Some(command) = command {
                        deferred = Some(command);
                    }
                }
                Err(error) => {
                    let _ = queue.discard_waiting().await;
                    return Err(error);
                }
            }
            continue;
        }
        if let Some(command) = deferred.take() {
            if command == "/quit" {
                return Ok(());
            }
            handle_switch(
                session,
                store,
                logical_session_id,
                context,
                &command,
                &mut broker,
            )
            .await;
            continue;
        }
        let line = tokio::select! {
            biased;
            _ = session.wait_remote_closed() => {
                let binding = store.latest_binding(logical_session_id).await?;
                anyhow::ensure!(
                    binding.native_session_id == session.native_id
                        && binding.harness_id.as_str() == context.current_harness.as_str(),
                    "native session binding changed"
                );
                eprintln!("Remote harness disconnected; reconnecting");
                let recovered = session.recover_remote(&binding.cwd).await?;
                std::mem::replace(session, recovered).shutdown().await;
                eprintln!("Remote harness reconnected");
                continue;
            }
            line = lines.next_line() => line?,
        };
        let Some(line) = line else {
            break;
        };
        if line.trim().is_empty() {
            continue;
        }
        if line == "/quit" {
            break;
        }
        if line.starts_with("/switch ") {
            handle_switch(
                session,
                store,
                logical_session_id,
                context,
                &line,
                &mut broker,
            )
            .await;
            continue;
        }
        if line.starts_with('/') {
            eprintln!("Use plain text for a prompt, /cancel-turn, /switch <harness>, or /quit.");
            continue;
        }
        terminal_approvals::submit_interactive(&queue, line).await;
    }
    Ok(())
}

async fn handle_switch(
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    context: &mut TerminalSessionContext<'_>,
    command: &str,
    broker: &mut DecisionBroker,
) {
    let Some(next) = command.strip_prefix("/switch ") else {
        eprintln!("Switch failed: invalid harness");
        return;
    };
    let next = next.trim();
    if next.is_empty()
        || next == context.current_harness.as_str()
        || next.chars().any(char::is_control)
    {
        eprintln!("Switch failed: invalid harness");
        return;
    }
    let registry = match context.registry.refresh().await {
        Ok(registry) => registry,
        Err(error) => {
            eprintln!("Switch failed: {error}");
            return;
        }
    };
    match prepare_switch(
        store,
        logical_session_id,
        registry.as_ref(),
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
            context.current_is_local = matches!(registry.harness(next), Ok(Harness::Stdio { .. }));
            *broker = DecisionBroker::new((*store).clone(), logical_session_id);
            eprintln!("Harness: {next}");
        }
        Err(error) => eprintln!("Switch failed: {error}"),
    }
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
