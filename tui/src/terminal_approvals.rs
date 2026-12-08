use acpc_core::approvals::DecisionBroker;
use acpc_core::{LocalEventStore, Session};
use acpc_protocol::approvals::{PermissionCard, PermissionDecision};
use acpc_protocol::events::Event;
use serde_json::Value;
use tokio::sync::broadcast::error::RecvError;
use uuid::Uuid;

use crate::session_output;
use crate::terminal_input::TerminalInput;

pub async fn prompt_interactive(
    session: &mut Session,
    store: &LocalEventStore,
    id: Uuid,
    text: &str,
    lines: &mut TerminalInput,
    broker: &DecisionBroker,
    display: impl FnMut(Value),
) -> anyhow::Result<()> {
    let mut events = broker.subscribe();
    let prompt = session_output::prompt(session, store, id, text, display, Some(broker));
    tokio::pin!(prompt);
    let mut current: Option<PermissionCard> = None;
    let mut displayed = None;
    loop {
        tokio::select! {
            result = &mut prompt => return result,
            event = events.recv() => {
                match event {
                    Ok(event) => match event.event {
                        Event::PermissionRequested { .. } | Event::PermissionResolved { .. } => {
                            refresh_current(broker, &mut current, &mut displayed).await;
                        }
                        _ => {}
                    },
                    Err(RecvError::Lagged(_)) => refresh_current(broker, &mut current, &mut displayed).await,
                    Err(RecvError::Closed) => {}
                }
            }
            line = lines.next_line(), if current.is_some() => {
                match line {
                    Ok(Some(line)) => {
                        handle_decision_line(broker, current.as_ref(), &line).await?;
                        refresh_current(broker, &mut current, &mut displayed).await;
                    }
                    Ok(None) => {
                        cancel_all(broker).await?;
                        refresh_current(broker, &mut current, &mut displayed).await;
                    }
                    Err(error) => {
                        let _ = cancel_all(broker).await;
                        return Err(error.into());
                    }
                }
            }
        }
    }
}

async fn refresh_current(
    broker: &DecisionBroker,
    current: &mut Option<PermissionCard>,
    displayed: &mut Option<Uuid>,
) {
    let pending = broker.pending().await;
    *current = pending.into_iter().next();
    if let Some(card) = current {
        if *displayed != Some(card.decision_id) {
            let mut choices = Vec::new();
            if card.can_approve {
                choices.push("/approve");
            }
            choices.push("/deny");
            if card.can_always_this_session {
                choices.push("/always-this-session");
            }
            choices.push("/cancel");
            eprintln!("Approval: {} ({})", card.title, choices.join(", "));
            *displayed = Some(card.decision_id);
        }
    } else {
        *displayed = None;
    }
}

async fn handle_decision_line(
    broker: &DecisionBroker,
    current: Option<&PermissionCard>,
    line: &str,
) -> anyhow::Result<()> {
    let Some(card) = current else {
        return Ok(());
    };
    let decision = match line.trim() {
        "/approve" => Some(PermissionDecision::Approve),
        "/deny" => Some(PermissionDecision::Deny),
        "/always-this-session" => Some(PermissionDecision::AlwaysThisSession),
        "/cancel" => Some(PermissionDecision::Cancel),
        _ => None,
    };
    let Some(decision) = decision else {
        eprintln!(
            "Choose /approve, /deny, /always-this-session, or /cancel for the active approval."
        );
        return Ok(());
    };
    match broker.resolve(card.decision_id, decision).await? {
        acpc_protocol::approvals::DecisionAcknowledgment::Resolved
        | acpc_protocol::approvals::DecisionAcknowledgment::AlreadyResolved
        | acpc_protocol::approvals::DecisionAcknowledgment::Unknown => {}
        acpc_protocol::approvals::DecisionAcknowledgment::Invalid => {
            eprintln!("That decision is not available for the active approval.");
        }
    }
    Ok(())
}

async fn cancel_all(broker: &DecisionBroker) -> anyhow::Result<()> {
    for card in broker.pending().await {
        broker
            .resolve(card.decision_id, PermissionDecision::Cancel)
            .await?;
    }
    Ok(())
}
