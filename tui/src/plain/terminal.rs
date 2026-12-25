use std::io::{self, Write};

use acpc_core::approvals::DecisionBroker;
use acpc_core::orchestration::OrchestrationConfig;
use acpc_core::{LocalEventStore, Session};
use uuid::Uuid;

use super::interactive_session::InteractiveSession;
use crate::terminal_session::TerminalSessionContext;
use crate::terminal_text::TerminalText;
use crate::{orchestration_output, session_output};

pub(crate) async fn run_plain_or_oneshot(
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    prompt: Option<String>,
    context: &mut TerminalSessionContext,
) -> anyhow::Result<()> {
    if let Some(prompt) = prompt {
        return run_oneshot(session, store, logical_session_id, &prompt, context).await;
    }
    InteractiveSession::open(session, store, logical_session_id, context)
        .await?
        .run()
        .await
}

async fn run_oneshot(
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    prompt: &str,
    context: &TerminalSessionContext,
) -> anyhow::Result<()> {
    if let Some(active) = context.orchestration.as_ref() {
        let registry = store.load_registry().await?;
        return Box::pin(orchestration_output::prompt(
            session,
            store,
            logical_session_id,
            prompt,
            OrchestrationConfig {
                registry: &registry,
                store,
                local_cwd: &context.local_cwd,
                active,
                approval_mode: None,
            },
            context.headless_posture.clone(),
        ))
        .await;
    }
    let broker = DecisionBroker::new(store.clone(), logical_session_id)
        .with_posture(context.headless_posture.clone());
    orchestration_output::announce_posture(&context.headless_posture);
    orchestration_output::enter_manual_mode(session).await?;
    let mut text = TerminalText::default();
    Box::pin(session_output::prompt(
        session,
        store,
        logical_session_id,
        prompt,
        |update| display_text(&text.push(&update)),
        Some(&broker),
    ))
    .await
}

pub(super) fn display_text(text: &str) -> io::Result<()> {
    if text.is_empty() {
        return Ok(());
    }
    let mut stdout = io::stdout().lock();
    stdout.write_all(text.as_bytes())?;
    let _ = stdout.flush();
    Ok(())
}
