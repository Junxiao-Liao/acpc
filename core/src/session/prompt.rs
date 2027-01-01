use acpc_protocol::orchestration::FailureKind;
use std::collections::HashSet;

use super::announced_tools::AnnouncedTools;
use super::cancel::send_cancellation;
use super::steer::SteerState;
use super::{
    CANCELLED_PROMPT_UNFINISHED, CancellationToken, DecisionBroker, Duration, Failure,
    FuturesUnordered, Instant, PROMPT_CANCELLED, PROMPT_EMPTY, PROMPT_FAILED, RpcMessage, Session,
    SteerOutcome, StreamExt, TurnOutcome, Value, Version, ensure, json, mpsc, own_session_update,
    session_notice, t, timeout,
};

use super::turn::{
    AgentRequest, PendingDecision, PromptEvent, TurnContext, TurnIo, TurnRuntime,
    apply_state_update, has_non_empty_message, is_prompt_evidence, prompt_response_effect,
    record_failure_notice,
};
use crate::diagnostics::{Operation, Timed, Timing};
use crate::session_delegation::follow_limited_tools;

pub(crate) struct SteeringChannels<'a> {
    pub rx: &'a mut mpsc::UnboundedReceiver<String>,
    pub tx: mpsc::UnboundedSender<SteerOutcome>,
}

enum PromptPermission<'a> {
    None,
    Broker(&'a DecisionBroker),
    Unattended(super::UnattendedPermission),
}

impl<'a> PromptPermission<'a> {
    fn from_broker(broker: Option<&'a DecisionBroker>) -> Self {
        broker.map_or(Self::None, Self::Broker)
    }

    fn broker(&self) -> Option<&'a DecisionBroker> {
        match self {
            Self::Broker(broker) => Some(broker),
            Self::None | Self::Unattended(_) => None,
        }
    }

    fn unattended(&self) -> Option<super::UnattendedPermission> {
        match self {
            Self::Unattended(policy) => Some(*policy),
            Self::None | Self::Broker(_) => None,
        }
    }
}

impl Session {
    pub async fn prompt(
        &mut self,
        text: &str,
        on_update: impl AsyncFnMut(Value) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        self.prompt_with_decisions(text, None, on_update).await
    }

    pub(crate) async fn prompt_with_unattended_permission(
        &mut self,
        text: &str,
        permission: super::UnattendedPermission,
        on_update: impl AsyncFnMut(Value) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let outcome = self
            .prompt_controlled_inner(
                text,
                PromptPermission::Unattended(permission),
                CancellationToken::new(),
                on_update,
                None,
            )
            .await?;
        match outcome {
            TurnOutcome::Finished => Ok(()),
            TurnOutcome::Cancelled => Err(Failure::error(
                FailureKind::Cancelled,
                t!(PROMPT_CANCELLED).to_string(),
            )),
            TurnOutcome::Failed => Err(Failure::error(
                FailureKind::Failed,
                t!(PROMPT_FAILED).to_string(),
            )),
        }
    }

    pub async fn prompt_with_decisions(
        &mut self,
        text: &str,
        broker: Option<&DecisionBroker>,
        on_update: impl AsyncFnMut(Value) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let outcome = self
            .prompt_controlled(text, broker, CancellationToken::new(), on_update)
            .await?;
        match outcome {
            TurnOutcome::Finished => Ok(()),
            TurnOutcome::Cancelled => Err(Failure::error(
                FailureKind::Cancelled,
                t!(PROMPT_CANCELLED).to_string(),
            )),
            TurnOutcome::Failed => Err(Failure::error(
                FailureKind::Failed,
                t!(PROMPT_FAILED).to_string(),
            )),
        }
    }

    pub async fn prompt_controlled(
        &mut self,
        text: &str,
        broker: Option<&DecisionBroker>,
        cancellation: CancellationToken,
        on_update: impl AsyncFnMut(Value) -> anyhow::Result<()>,
    ) -> anyhow::Result<TurnOutcome> {
        self.prompt_controlled_inner(
            text,
            PromptPermission::from_broker(broker),
            cancellation,
            on_update,
            None,
        )
        .await
    }

    pub(crate) async fn prompt_controlled_with_steering(
        &mut self,
        text: &str,
        broker: Option<&DecisionBroker>,
        cancellation: CancellationToken,
        on_update: impl AsyncFnMut(Value) -> anyhow::Result<()>,
        steering: Option<SteeringChannels<'_>>,
    ) -> anyhow::Result<TurnOutcome> {
        self.prompt_controlled_inner(
            text,
            PromptPermission::from_broker(broker),
            cancellation,
            on_update,
            steering,
        )
        .await
    }

    async fn prompt_controlled_inner(
        &mut self,
        text: &str,
        permission: PromptPermission<'_>,
        cancellation: CancellationToken,
        on_update: impl AsyncFnMut(Value) -> anyhow::Result<()>,
        steering: Option<SteeringChannels<'_>>,
    ) -> anyhow::Result<TurnOutcome> {
        let timing = Timing::start(Operation::HarnessPrompt);
        let outcome = self
            .send_prompt(text, permission, cancellation, on_update, steering)
            .await;
        let harness = &self.peer.log_fields;
        timing.end(Timed {
            failed: outcome.is_err(),
            subject: harness.harness_id.as_deref(),
            session_id: harness.session_id.as_deref(),
        });
        outcome
    }

    async fn send_prompt(
        &mut self,
        text: &str,
        permission: PromptPermission<'_>,
        cancellation: CancellationToken,
        mut on_update: impl AsyncFnMut(Value) -> anyhow::Result<()>,
        steering: Option<SteeringChannels<'_>>,
    ) -> anyhow::Result<TurnOutcome> {
        let broker = permission.broker();
        let unattended_permission = permission.unattended();
        let (mut steer_rx, steer_tx) = match steering {
            Some(channels) => (Some(channels.rx), Some(channels.tx)),
            None => (None, None),
        };
        ensure!(!text.is_empty(), t!(PROMPT_EMPTY).to_string());
        if let Some(broker) = broker {
            broker.set_native_auto(self.controls.supports_native_auto_mode());
        }
        let mut pending_replies = FuturesUnordered::<PendingDecision>::new();
        let primary = async {
            let note = self
                .first_prompt_note
                .filter(|_| !text.trim_start().starts_with('/'));
            let content: Vec<Value> = std::iter::once(text)
                .chain(note)
                .map(|text| json!({"type":"text","text":text}))
                .collect();
            let request_id = self
                .peer
                .start_request(
                    "session/prompt",
                    json!({"sessionId":self.native_id,"prompt":content}),
                )
                .await?;
            if note.is_some() {
                self.first_prompt_note = None;
            }
            let immediate_steer_ack = !self.negotiated.capabilities.mid_turn_steer
                && self.negotiated.capabilities.mid_turn_prompts;
            let steer_method = if self.negotiated.capabilities.mid_turn_steer {
                "session/steer"
            } else {
                "session/prompt"
            };
            let context = TurnContext {
                broker,
                unattended_permission,
                cancellation: &cancellation,
                steer_tx: steer_tx.as_ref(),
                version: self.negotiated.version,
            };
            let mut runtime = TurnRuntime {
                expected_id: Value::from(request_id),
                acknowledged: false,
                completion: None,
                prompt_evidence: false,
                has_agent_message: false,
                failure_notices: Vec::new(),
                went_on_after_notice: false,
                refusals_told: HashSet::new(),
                cancel_requested: false,
                cancel_deadline: None,
                steer: SteerState::new(immediate_steer_ack, steer_method),
                announced_tools: AnnouncedTools::default(),
            };
            let mut io = TurnIo {
                pending_replies: &mut pending_replies,
                on_update: &mut on_update,
            };
            let outcome = self
                .run_prompt_loop(&context, &mut runtime, &mut steer_rx, &mut io)
                .await;
            runtime.steer.drain_pending(context.steer_tx);
            outcome
        }
        .await;
        let cancellation = match broker {
            Some(broker) => broker.cancel_pending().await,
            None => Ok(()),
        };
        let drain_error = if primary.is_ok() {
            self.drain_pending_replies(&mut pending_replies).await
        } else {
            None
        };
        let primary = primary?;
        cancellation?;
        match drain_error {
            Some(error) => Err(error),
            None => Ok(primary),
        }
    }

    async fn run_prompt_loop<F>(
        &mut self,
        context: &TurnContext<'_>,
        runtime: &mut TurnRuntime,
        steer_rx: &mut Option<&mut mpsc::UnboundedReceiver<String>>,
        io: &mut TurnIo<'_, F>,
    ) -> anyhow::Result<TurnOutcome>
    where
        F: AsyncFnMut(Value) -> anyhow::Result<()>,
    {
        loop {
            if context.version == Version::V2
                && runtime.acknowledged
                && let Some(outcome) = runtime.completion.take()
            {
                return Ok(outcome);
            }
            let event = self
                .next_prompt_event(&mut *io.pending_replies, steer_rx, context, runtime)
                .await?;
            match event {
                PromptEvent::Message(message) => {
                    if let Some(outcome) = self
                        .handle_prompt_message(message, context, runtime, io)
                        .await?
                    {
                        return Ok(outcome);
                    }
                }
                PromptEvent::Notice(notice) => (io.on_update)(session_notice(notice)).await?,
                PromptEvent::Ignored => {}
                PromptEvent::Steer(text) => {
                    runtime
                        .steer
                        .submit(&mut self.peer, &self.native_id, text, context.steer_tx)
                        .await;
                }
                PromptEvent::SteerClosed => {
                    *steer_rx = None;
                }
                PromptEvent::CancelRequested => {
                    runtime.cancel_requested = true;
                    let deadline = Instant::now() + Duration::from_secs(5);
                    runtime.cancel_deadline = Some(deadline);
                    send_cancellation(&mut self.peer, &self.native_id, context.broker, deadline)
                        .await?;
                }
                PromptEvent::CancelDeadline => {
                    return Err(Failure::error(
                        FailureKind::TimedOut,
                        t!(CANCELLED_PROMPT_UNFINISHED).to_string(),
                    ));
                }
                PromptEvent::SteerDeadline => {
                    runtime
                        .steer
                        .expire(&mut self.peer, &self.native_id, context.steer_tx)
                        .await;
                }
            }
        }
    }

    async fn handle_prompt_message<F>(
        &mut self,
        message: RpcMessage,
        context: &TurnContext<'_>,
        runtime: &mut TurnRuntime,
        io: &mut TurnIo<'_, F>,
    ) -> anyhow::Result<Option<TurnOutcome>>
    where
        F: AsyncFnMut(Value) -> anyhow::Result<()>,
    {
        match message {
            RpcMessage::Response { id, outcome } if runtime.steer.matches_response(&id) => {
                runtime
                    .steer
                    .finish_response(&mut self.peer, &self.native_id, &outcome, context.steer_tx)
                    .await;
                Ok(None)
            }
            RpcMessage::Response { id, outcome } if id == runtime.expected_id => {
                prompt_response_effect(runtime, context.version, outcome)
            }
            RpcMessage::Response { .. } => Ok(None),
            RpcMessage::Request { id, method, params } => {
                self.handle_agent_request(
                    AgentRequest { id, method, params },
                    context,
                    runtime,
                    io,
                )
                .await?;
                Ok(None)
            }
            RpcMessage::Notification { method, params } => {
                self.handle_session_notification(method, params, context, runtime, io)
                    .await?;
                Ok(None)
            }
        }
    }

    async fn handle_session_notification<F>(
        &mut self,
        method: String,
        params: Value,
        context: &TurnContext<'_>,
        runtime: &mut TurnRuntime,
        io: &mut TurnIo<'_, F>,
    ) -> anyhow::Result<()>
    where
        F: AsyncFnMut(Value) -> anyhow::Result<()>,
    {
        if method == "$/cancel_request" {
            if let (Some(broker), Some(request_id)) = (context.broker, params.get("requestId")) {
                broker.cancel_rpc_request(request_id).await?;
            }
            return Ok(());
        }
        if method != "session/update" {
            return Ok(());
        }
        let Some(update) = own_session_update(&params, &self.native_id) else {
            return Ok(());
        };
        let update = self.with_offered_models(update);
        (io.on_update)(update.clone()).await?;
        if let Some(tool_call) = runtime.announced_tools.described(&update) {
            follow_limited_tools(self.delegation.as_ref(), &tool_call);
        }
        runtime
            .announced_tools
            .follow(&update, self.peer.log_fields.session_id.as_deref());
        self.follow_update(&update);
        record_failure_notice(runtime, &update);
        if context.version != Version::V2 {
            return Ok(());
        }
        let kind = update
            .get("sessionUpdate")
            .and_then(Value::as_str)
            .unwrap_or("");
        if kind == "state_update" {
            apply_state_update(runtime, &update)?;
        } else {
            if has_non_empty_message(&update) {
                runtime.has_agent_message = true;
            } else if kind == "tool_call" {
                runtime.has_agent_message = false;
            }
            if is_prompt_evidence(kind) {
                runtime.prompt_evidence = true;
            }
        }
        Ok(())
    }

    async fn drain_pending_replies(
        &mut self,
        pending_replies: &mut FuturesUnordered<PendingDecision>,
    ) -> Option<anyhow::Error> {
        let mut drain_error = None;
        let _ = timeout(Duration::from_secs(2), async {
            while let Some(reply) = pending_replies.next().await {
                match reply {
                    Ok(Some(reply)) => {
                        let _ = self.peer.send(reply).await;
                    }
                    Ok(None) => {}
                    Err(error) => {
                        if drain_error.is_none() {
                            drain_error = Some(error);
                        }
                    }
                }
            }
        })
        .await;
        drain_error
    }
}
