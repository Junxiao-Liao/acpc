use acpc_core::approvals::DecisionBroker;
use acpc_core::handoff::MessageToSend;
use acpc_core::orchestration::{OrchestrationConfig, swarm_task};
use acpc_core::research::parse_research_command;
use acpc_core::{LocalEventStore, Session};
use uuid::Uuid;

use super::interactive_session::InteractiveSession;
use super::research::run_oneshot_research;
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
        if let Some(command) = parse_research_command(&prompt) {
            return Box::pin(run_oneshot_research(
                session,
                store,
                logical_session_id,
                command,
                context,
            ))
            .await;
        }
        return run_oneshot(session, store, logical_session_id, &prompt, context).await;
    }
    let opened = Box::pin(InteractiveSession::open(
        session,
        store,
        logical_session_id,
        context,
    ));
    Box::pin(opened.await?.run()).await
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
            },
            context.headless_posture.clone(),
        ))
        .await;
    }
    swarm_task(prompt, false)?;
    let broker = DecisionBroker::new(store.clone(), logical_session_id)
        .with_posture(context.headless_posture.clone());
    orchestration_output::announce_posture(&context.headless_posture);
    orchestration_output::enter_manual_mode(session).await?;
    let mut text = TerminalText::default();
    Box::pin(session_output::prompt(
        session,
        MessageToSend {
            store,
            logical_session_id,
            turn_id: None,
            local_cwd: Some(&context.local_cwd),
            text: prompt,
        },
        |update| text.show(&update),
        Some(&broker),
    ))
    .await
}
