use acpc_core::approvals::DecisionBroker;
use acpc_core::turn_queue::{QueuedTurn, TurnOutcome, TurnQueue};
use acpc_core::{LocalEventStore, Session};
use acpc_protocol::approvals::{PermissionCard, PermissionDecision};
use acpc_protocol::events::Event;
use serde_json::Value;
use tokio::sync::broadcast::error::RecvError;
use uuid::Uuid;

use crate::session_output;
use crate::terminal_input::TerminalInput;

pub struct TurnInput<'a> {
    pub store: &'a LocalEventStore,
    pub logical_session_id: Uuid,
    pub queue: &'a TurnQueue,
    pub broker: &'a DecisionBroker,
}

pub async fn submit_interactive(queue: &TurnQueue, text: String) {
    match queue.submit(text).await {
        Ok(_) => eprintln!("Prompt queued"),
        Err(error) => eprintln!("Prompt not queued: {error}"),
    }
}

pub async fn run_queued_turn(
    session: &mut Session,
    turn: &QueuedTurn,
    lines: &mut TerminalInput,
    input: TurnInput<'_>,
    input_locked: bool,
    display: impl FnMut(Value),
) -> anyhow::Result<Option<String>> {
    let TurnInput {
        store,
        logical_session_id,
        queue,
        broker,
    } = input;
    let mut events = broker.subscribe();
    let prompt = session_output::queued_prompt(
        session,
        store,
        logical_session_id,
        turn,
        queue,
        broker,
        display,
    );
    tokio::pin!(prompt);
    let result: anyhow::Result<Option<String>> = async {
        let mut current: Option<PermissionCard> = None;
        let mut displayed = None;
        let mut deferred = None::<String>;
        let mut eof = false;
        loop {
            tokio::select! {
                result = &mut prompt => break result.map(|()| deferred),
                event = events.recv() => {
                    match event {
                        Ok(event) => match event.event {
                            Event::PermissionRequested { .. } | Event::PermissionResolved { .. } => {
                                let decisions_unavailable =
                                    eof || input_locked || deferred.is_some();
                                refresh_current(
                                    broker,
                                    &mut current,
                                    &mut displayed,
                                    decisions_unavailable,
                                )
                                .await?;
                            }
                            _ => {}
                        },
                        Err(RecvError::Lagged(_)) => {
                            let decisions_unavailable =
                                eof || input_locked || deferred.is_some();
                            refresh_current(
                                broker,
                                &mut current,
                                &mut displayed,
                                decisions_unavailable,
                            )
                            .await?;
                        }
                        Err(RecvError::Closed) => {}
                    }
                }
                line = lines.next_line(), if !eof && deferred.is_none() && !input_locked => {
                    match line {
                        Ok(Some(line)) => {
                            handle_input_line(
                                broker,
                                queue,
                                turn,
                                current.as_ref(),
                                &line,
                                &mut deferred,
                            )
                            .await?;
                            let decisions_unavailable =
                                eof || input_locked || deferred.is_some();
                            refresh_current(
                                broker,
                                &mut current,
                                &mut displayed,
                                decisions_unavailable,
                            )
                            .await?;
                        }
                        Ok(None) => {
                            eof = true;
                            let decisions_unavailable =
                                eof || input_locked || deferred.is_some();
                            refresh_current(
                                broker,
                                &mut current,
                                &mut displayed,
                                decisions_unavailable,
                            )
                            .await?;
                        }
                        Err(error) => break Err(error.into()),
                    }
                }
            }
        }
    }
    .await;
    match result {
        Ok(command) => Ok(command),
        Err(error) => {
            cancel_all(broker).await.ok();
            queue.finish(turn.id, TurnOutcome::Failed).await.ok();
            Err(error)
        }
    }
}

async fn handle_input_line(
    broker: &DecisionBroker,
    queue: &TurnQueue,
    turn: &QueuedTurn,
    current: Option<&PermissionCard>,
    line: &str,
    deferred: &mut Option<String>,
) -> anyhow::Result<()> {
    if line.trim().is_empty() {
        return Ok(());
    }
    if line == "/quit" || line.starts_with("/switch ") {
        *deferred = Some(line.to_owned());
        return Ok(());
    }
    if line == "/cancel-turn" {
        if queue.cancel_active(turn.id).await? {
            eprintln!("Turn cancellation requested");
        }
        return Ok(());
    }
    if matches!(
        line,
        "/approve" | "/deny" | "/always-this-session" | "/cancel"
    ) {
        let Some(card) = current else {
            eprintln!("There is no active approval for that decision.");
            return Ok(());
        };
        let decision = match line {
            "/approve" => PermissionDecision::Approve,
            "/deny" => PermissionDecision::Deny,
            "/always-this-session" => PermissionDecision::AlwaysThisSession,
            _ => PermissionDecision::Cancel,
        };
        match broker.resolve(card.decision_id, decision).await? {
            acpc_protocol::approvals::DecisionAcknowledgment::Resolved
            | acpc_protocol::approvals::DecisionAcknowledgment::AlreadyResolved
            | acpc_protocol::approvals::DecisionAcknowledgment::Unknown => {}
            acpc_protocol::approvals::DecisionAcknowledgment::Invalid => {
                eprintln!("That decision is not available for the active approval.");
            }
        }
        return Ok(());
    }
    if line.starts_with('/') {
        eprintln!("Use plain text for a prompt, /cancel-turn, /switch <harness>, or /quit.");
        return Ok(());
    }
    submit_interactive(queue, line.to_owned()).await;
    Ok(())
}

async fn refresh_current(
    broker: &DecisionBroker,
    current: &mut Option<PermissionCard>,
    displayed: &mut Option<Uuid>,
    decisions_unavailable: bool,
) -> anyhow::Result<()> {
    let pending = broker.pending().await;
    if decisions_unavailable {
        for card in pending {
            broker
                .resolve(card.decision_id, PermissionDecision::Cancel)
                .await?;
        }
        *current = None;
        *displayed = None;
        return Ok(());
    }
    *current = pending.into_iter().next();
    if let Some(card) = current
        && *displayed != Some(card.decision_id)
    {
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
    if current.is_none() {
        *displayed = None;
    }
    Ok(())
}

async fn cancel_all(broker: &DecisionBroker) -> anyhow::Result<()> {
    let mut result = Ok(());
    for card in broker.pending().await {
        if let Err(error) = broker
            .resolve(card.decision_id, PermissionDecision::Cancel)
            .await
            && result.is_ok()
        {
            result = Err(error);
        }
    }
    result
}
