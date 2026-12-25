use acpc_core::approvals::{BrokerCard, DecisionBroker};
use acpc_core::research::parse_research_command;
use acpc_core::turn_queue::{QueuedTurn, TurnOutcome, TurnQueue};
use acpc_core::{LocalEventStore, Session, TierCandidate};
use acpc_protocol::approvals::PermissionDecision;
use acpc_protocol::capabilities::SessionControls;
use acpc_protocol::elicitation::FormDecision;
use acpc_protocol::events::{Event, SessionEvent};
use acpc_protocol::orchestration::Tier;
use serde_json::Value;
use std::collections::BTreeMap;
use std::future::Future;
use std::io;

use tokio::sync::broadcast::{self, error::RecvError};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use rust_i18n::t;

use super::research::queue_research;
use super::turn_bridge::TurnBridgeFrontEnd;
use crate::bridge::controller::handle_bridge_command;
use crate::cli::terminal_output::write_stderr_line;
use crate::remote_bridge::{BridgeCommand, LiveBridge};
use crate::session_output;
use crate::strings::cli;
use crate::terminal_bridge_commands::recv_bridge;
use crate::terminal_form::{parse_answer, render_form};
use crate::terminal_input::TerminalInput;
use crate::terminal_session::TerminalSessionContext;

const ALLOW_WEB_COMMAND: &str = "/allow-web-for-this-research";

#[derive(Clone, Copy)]
pub(crate) struct TurnInput<'a> {
    pub store: &'a LocalEventStore,
    pub logical_session_id: Uuid,
    pub queue: &'a TurnQueue,
    pub broker: &'a DecisionBroker,
    pub controls: &'a watch::Sender<SessionControls>,
}

impl TurnInput<'_> {
    pub(super) fn note_controls(&self, update: &Value) {
        self.controls
            .send_modify(|controls| controls.apply_session_update(update));
    }
}

pub(crate) struct TurnChannels<'a> {
    pub lines: &'a mut TerminalInput,
    pub input_locked: bool,
    pub bridge: &'a mut Option<LiveBridge>,
    pub context: &'a TerminalSessionContext,
}

#[derive(Default)]
pub(crate) struct RequestsAfterTurn {
    pub switch: Option<String>,
    pub mode: Option<String>,
    pub candidates: BTreeMap<Tier, TierCandidate>,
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
    channels: TurnChannels<'_>,
    input: TurnInput<'_>,
    display: impl FnMut(Value) -> io::Result<()>,
) -> anyhow::Result<RequestsAfterTurn> {
    let prompt = session_output::queued_prompt(session, turn, input, display);
    drive_queued_turn(prompt, turn, channels, input).await
}

pub(crate) async fn drive_queued_turn(
    prompt: impl Future<Output = anyhow::Result<()>>,
    turn: &QueuedTurn,
    channels: TurnChannels<'_>,
    input: TurnInput<'_>,
) -> anyhow::Result<RequestsAfterTurn> {
    let TurnInput { queue, broker, .. } = input;
    let mut decisions = TurnDecisions {
        input,
        input_locked: channels.input_locked,
        input_ended: false,
        current: None,
        displayed: None,
        requests: RequestsAfterTurn::default(),
    };
    let events = broker.subscribe();
    let turn_over = CancellationToken::new();
    let prompt = async {
        prompt.await?;
        turn_over.cancel();
        Ok(())
    };
    let result = tokio::try_join!(
        prompt,
        decisions.follow_input(turn, channels, events, &turn_over)
    );
    match result {
        Ok(_) => Ok(decisions.requests),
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
        "/approve" | "/deny" | "/always-this-session" | ALLOW_WEB_COMMAND | "/cancel"
    ) {
        match current {
            Some(BrokerCard::Permission(card)) => {
                let decision = match line {
                    "/approve" => PermissionDecision::Approve,
                    "/deny" => PermissionDecision::Deny,
                    "/always-this-session" => PermissionDecision::AlwaysThisSession,
                    ALLOW_WEB_COMMAND if card.web_for_research => {
                        PermissionDecision::AlwaysThisSession
                    }
                    ALLOW_WEB_COMMAND => {
                        write_stderr_line(t!(cli::PLAIN_DECISION_UNAVAILABLE));
                        return Ok(());
                    }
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

fn decisions_may_have_changed(event: Result<Event, RecvError>) -> bool {
    match event {
        Ok(event) => matches!(
            event,
            Event::PermissionRequested { .. }
                | Event::PermissionResolved { .. }
                | Event::PermissionWithdrawn { .. }
                | Event::ElicitationRequested { .. }
                | Event::ElicitationResolved { .. }
        ),
        Err(RecvError::Lagged(_)) => true,
        Err(RecvError::Closed) => false,
    }
}

struct TurnDecisions<'a> {
    input: TurnInput<'a>,
    input_locked: bool,
    input_ended: bool,
    current: Option<BrokerCard>,
    displayed: Option<Uuid>,
    requests: RequestsAfterTurn,
}

impl TurnDecisions<'_> {
    async fn follow_input(
        &mut self,
        turn: &QueuedTurn,
        channels: TurnChannels<'_>,
        mut events: broadcast::Receiver<SessionEvent>,
        turn_over: &CancellationToken,
    ) -> anyhow::Result<()> {
        let TurnChannels {
            lines,
            bridge,
            context,
            ..
        } = channels;
        let interrupt = tokio::signal::ctrl_c();
        tokio::pin!(interrupt);
        let mut interrupted = false;
        loop {
            tokio::select! {
                biased;
                _ = turn_over.cancelled() => return Ok(()),
                _ = &mut interrupt, if !interrupted => {
                    interrupted = true;
                    if self.input.queue.cancel_active(turn.id).await? {
                        write_stderr_line(t!(cli::PLAIN_TURN_CANCELLATION_REQUESTED));
                    }
                }
                event = events.recv() => {
                    if decisions_may_have_changed(event.map(|event| event.event)) {
                        self.refresh().await?;
                    }
                }
                Some(command) = recv_bridge(bridge) => {
                    self.handle_bridge_command(command, context).await;
                }
                line = lines.next_line(), if self.accepts_input() => {
                    self.handle_input(turn, line?).await?;
                }
            }
        }
    }

    async fn handle_bridge_command(
        &mut self,
        command: BridgeCommand,
        context: &TerminalSessionContext,
    ) {
        let mut front_end = TurnBridgeFrontEnd {
            input: self.input,
            context,
            requests: &mut self.requests,
        };
        Box::pin(handle_bridge_command(command, &mut front_end)).await;
    }

    fn accepts_input(&self) -> bool {
        !self.input_ended && !self.input_locked && self.requests.switch.is_none()
    }

    async fn handle_input(
        &mut self,
        turn: &QueuedTurn,
        line: Option<String>,
    ) -> anyhow::Result<()> {
        let stops_research = turn.research.is_some() && self.current.is_none();
        match line {
            Some(line) if line == "/cancel" && stops_research => {
                self.input.queue.cancel_active(turn.id).await?;
            }
            Some(line) => {
                if let Some(command) = parse_research_command(&line) {
                    let TurnInput {
                        store,
                        logical_session_id,
                        queue,
                        ..
                    } = self.input;
                    queue_research(store, logical_session_id, queue, command).await;
                    return Ok(());
                }
                handle_input_line(
                    self.input.broker,
                    self.input.queue,
                    self.current.as_ref(),
                    &line,
                    &mut self.requests.switch,
                )
                .await?;
            }
            None => self.input_ended = true,
        }
        self.refresh().await
    }

    async fn refresh(&mut self) -> anyhow::Result<()> {
        let pending = self.input.broker.cards().await;
        if !self.accepts_input() {
            for card in pending {
                cancel_card(self.input.broker, &card).await?;
            }
            self.current = None;
            self.displayed = None;
            return Ok(());
        }
        self.current = pending.into_iter().next();
        let decision_id = self.current.as_ref().map(BrokerCard::decision_id);
        if let Some(card) = &self.current
            && self.displayed != decision_id
        {
            show_card(card);
        }
        self.displayed = decision_id;
        Ok(())
    }
}

fn show_card(card: &BrokerCard) {
    match card {
        BrokerCard::Permission(card) => {
            let mut choices = Vec::new();
            if card.can_approve {
                choices.push("/approve");
            }
            choices.push("/deny");
            if card.can_always_this_session {
                choices.push(if card.web_for_research {
                    ALLOW_WEB_COMMAND
                } else {
                    "/always-this-session"
                });
            }
            choices.push("/cancel");
            let line = t!(
                cli::PLAIN_APPROVAL_LINE,
                title = card.title,
                choices = choices.join(", ")
            );
            write_stderr_line(match &card.origin {
                Some(origin) => format!("{origin} · {line}"),
                None => line.into_owned(),
            });
        }
        BrokerCard::Form(view) => render_form(view),
    }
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
