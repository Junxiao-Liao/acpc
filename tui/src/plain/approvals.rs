use acpc_core::approvals::{BrokerCard, DecisionBroker};
use acpc_core::turn_queue::{QueuedTurn, TurnOutcome, TurnQueue};
use acpc_core::{LocalEventStore, Session};
use acpc_protocol::approvals::PermissionDecision;
use acpc_protocol::elicitation::FormDecision;
use acpc_protocol::events::Event;
use serde_json::Value;
use std::future::Future;

use tokio::sync::broadcast::error::RecvError;
use uuid::Uuid;

use rust_i18n::t;

use crate::cli::terminal_output::write_stderr_line;
use crate::session_output;
use crate::strings::cli;
use crate::terminal_form::{parse_answer, render_form};
use crate::terminal_input::TerminalInput;

pub(crate) struct TurnInput<'a> {
    pub store: &'a LocalEventStore,
    pub logical_session_id: Uuid,
    pub queue: &'a TurnQueue,
    pub broker: &'a DecisionBroker,
}

pub(crate) async fn submit_interactive(queue: &TurnQueue, text: String) {
    match queue.submit(text).await {
        Ok(_) => write_stderr_line(t!(cli::PLAIN_PROMPT_QUEUED)),
        Err(error) => write_stderr_line(t!(cli::PLAIN_PROMPT_NOT_QUEUED, error = error)),
    }
}

pub(crate) async fn run_queued_turn(
    session: &mut Session,
    turn: &QueuedTurn,
    lines: &mut TerminalInput,
    input: TurnInput<'_>,
    input_locked: bool,
    display: impl FnMut(Value),
) -> anyhow::Result<Option<String>> {
    let prompt = session_output::queued_prompt(
        session,
        input.store,
        input.logical_session_id,
        turn,
        input.queue,
        input.broker,
        display,
    );
    drive_queued_turn(prompt, turn, lines, input, input_locked).await
}

pub(crate) async fn drive_queued_turn(
    prompt: impl Future<Output = anyhow::Result<()>>,
    turn: &QueuedTurn,
    lines: &mut TerminalInput,
    input: TurnInput<'_>,
    input_locked: bool,
) -> anyhow::Result<Option<String>> {
    let TurnInput {
        store: _,
        logical_session_id: _,
        queue,
        broker,
    } = input;
    let mut events = broker.subscribe();
    tokio::pin!(prompt);
    let result: anyhow::Result<Option<String>> = async {
        let mut current: Option<BrokerCard> = None;
        let mut displayed = None;
        let mut deferred = None::<String>;
        let mut eof = false;
        let interrupt = tokio::signal::ctrl_c();
        tokio::pin!(interrupt);
        let mut interrupted = false;
        loop {
            tokio::select! {
                result = &mut prompt => break result.map(|()| deferred),
                _ = &mut interrupt, if !interrupted => {
                    interrupted = true;
                    if queue.cancel_active(turn.id).await? {
                        write_stderr_line(t!(cli::PLAIN_TURN_CANCELLATION_REQUESTED));
                    }
                }
                event = events.recv() => {
                    match event {
                        Ok(event) => match event.event {
                            Event::PermissionRequested { .. }
                            | Event::PermissionResolved { .. }
                            | Event::PermissionWithdrawn { .. }
                            | Event::ElicitationRequested { .. }
                            | Event::ElicitationResolved { .. } => {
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
                            handle_input_line(broker, queue, current.as_ref(), &line, &mut deferred)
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
    current: Option<&BrokerCard>,
    line: &str,
    deferred: &mut Option<String>,
) -> anyhow::Result<()> {
    if line.trim().is_empty() {
        return Ok(());
    }
    if line.starts_with("/switch ") {
        *deferred = Some(line.to_owned());
        return Ok(());
    }
    if line == "/answer" || line.starts_with("/answer ") {
        let Some(BrokerCard::Form(view)) = current else {
            write_stderr_line(t!(cli::PLAIN_NO_ACTIVE_FORM_ANSWER));
            return Ok(());
        };
        let Ok(content) = parse_answer(line) else {
            write_stderr_line(t!(cli::PLAIN_ANSWER_JSON_HINT));
            return Ok(());
        };
        match broker
            .resolve_form(
                view.card.decision_id,
                FormDecision::Accept {
                    content,
                    notes: None,
                },
            )
            .await?
        {
            acpc_protocol::approvals::DecisionAcknowledgment::Resolved
            | acpc_protocol::approvals::DecisionAcknowledgment::AlreadyResolved
            | acpc_protocol::approvals::DecisionAcknowledgment::Unknown => {}
            acpc_protocol::approvals::DecisionAcknowledgment::Invalid => {
                write_stderr_line(t!(cli::PLAIN_ANSWER_MISMATCH));
            }
        }
        return Ok(());
    }
    if line == "/decline" {
        let Some(BrokerCard::Form(view)) = current else {
            write_stderr_line(t!(cli::PLAIN_NO_ACTIVE_FORM_DECLINE));
            return Ok(());
        };
        broker
            .resolve_form(view.card.decision_id, FormDecision::Decline)
            .await?;
        return Ok(());
    }
    if matches!(
        line,
        "/approve" | "/deny" | "/always-this-session" | "/cancel"
    ) {
        match current {
            Some(BrokerCard::Permission(card)) => {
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
                        write_stderr_line(t!(cli::PLAIN_DECISION_UNAVAILABLE));
                    }
                }
            }
            Some(BrokerCard::Form(view)) if line == "/cancel" => {
                broker
                    .resolve_form(view.card.decision_id, FormDecision::Cancel)
                    .await?;
            }
            Some(BrokerCard::Form(_)) => {
                write_stderr_line(t!(cli::PLAIN_FORM_ACTIONS_HINT));
            }
            None => {
                write_stderr_line(t!(cli::PLAIN_NO_ACTIVE_DECISION));
            }
        }
        return Ok(());
    }
    if line.starts_with('/') {
        write_stderr_line(t!(cli::PLAIN_TURN_INPUT_HINT));
        return Ok(());
    }
    submit_interactive(queue, line.to_owned()).await;
    Ok(())
}

async fn refresh_current(
    broker: &DecisionBroker,
    current: &mut Option<BrokerCard>,
    displayed: &mut Option<Uuid>,
    decisions_unavailable: bool,
) -> anyhow::Result<()> {
    let pending = broker.cards().await;
    if decisions_unavailable {
        for card in pending {
            cancel_card(broker, &card).await?;
        }
        *current = None;
        *displayed = None;
        return Ok(());
    }
    *current = pending.into_iter().next();
    if let Some(card) = current
        && *displayed != Some(card.decision_id())
    {
        let decision_id = card.decision_id();
        match card {
            BrokerCard::Permission(card) => {
                let mut choices = Vec::new();
                if card.can_approve {
                    choices.push("/approve");
                }
                choices.push("/deny");
                if card.can_always_this_session {
                    choices.push("/always-this-session");
                }
                choices.push("/cancel");
                write_stderr_line(t!(
                    cli::PLAIN_APPROVAL_LINE,
                    title = card.title,
                    choices = choices.join(", ")
                ));
            }
            BrokerCard::Form(view) => render_form(view),
        }
        *displayed = Some(decision_id);
    }
    if current.is_none() {
        *displayed = None;
    }
    Ok(())
}

async fn cancel_card(broker: &DecisionBroker, card: &BrokerCard) -> anyhow::Result<()> {
    match card {
        BrokerCard::Permission(card) => {
            broker
                .resolve(card.decision_id, PermissionDecision::Cancel)
                .await?;
        }
        BrokerCard::Form(view) => {
            broker
                .resolve_form(view.card.decision_id, FormDecision::Cancel)
                .await?;
        }
    }
    Ok(())
}

async fn cancel_all(broker: &DecisionBroker) -> anyhow::Result<()> {
    let mut result = Ok(());
    for card in broker.cards().await {
        if let Err(error) = cancel_card(broker, &card).await
            && result.is_ok()
        {
            result = Err(error);
        }
    }
    result
}
