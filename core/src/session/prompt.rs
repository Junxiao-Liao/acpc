use super::announced_tools::AnnouncedTools;
use super::cancel::{send_cancellation, wait_for_decision};
use super::steer::SteerState;
use super::{
    ApprovalOpening, CANCELLED_PROMPT_UNFINISHED, CancellationToken, DecisionBroker, DriverError,
    Duration, FuturesUnordered, Instant, PROMPT_CANCELLED, PROMPT_EMPTY, PROMPT_FAILED, RpcMessage,
    Session, SteerOutcome, StreamExt, TurnOutcome, UNSUPPORTED_CLIENT_RPC, Value, Version,
    cancel_reply, delegation_permission_reply, ensure, invalid_params, json, mpsc,
    own_session_update, parse_form, redacted_delegation_params, reject_agent_request, t, timeout,
};
use crate::orchestration::assignment::WorkingTurn;

use super::turn::{
    AgentRequest, PendingDecision, PromptEvent, TurnContext, TurnIo, TurnRuntime,
    apply_state_update, is_prompt_evidence, prompt_response_effect, record_failure_notice,
};

pub(crate) struct SteeringChannels<'a> {
    pub rx: &'a mut mpsc::UnboundedReceiver<String>,
    pub tx: mpsc::UnboundedSender<SteerOutcome>,
}

impl Session {
    pub async fn prompt(
        &mut self,
        text: &str,
        on_update: impl AsyncFnMut(Value) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        self.prompt_with_decisions(text, None, on_update).await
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
            TurnOutcome::Cancelled => Err(DriverError::cancelled(t!(PROMPT_CANCELLED).to_string())),
            TurnOutcome::Failed => Err(DriverError::transient(t!(PROMPT_FAILED).to_string())),
        }
    }

    pub async fn prompt_controlled(
        &mut self,
        text: &str,
        broker: Option<&DecisionBroker>,
        cancellation: CancellationToken,
        on_update: impl AsyncFnMut(Value) -> anyhow::Result<()>,
    ) -> anyhow::Result<TurnOutcome> {
        self.prompt_controlled_inner(text, broker, cancellation, on_update, None)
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
        self.prompt_controlled_inner(text, broker, cancellation, on_update, steering)
            .await
    }

    async fn prompt_controlled_inner(
        &mut self,
        text: &str,
        broker: Option<&DecisionBroker>,
        cancellation: CancellationToken,
        mut on_update: impl AsyncFnMut(Value) -> anyhow::Result<()>,
        steering: Option<SteeringChannels<'_>>,
    ) -> anyhow::Result<TurnOutcome> {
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
                cancellation: &cancellation,
                steer_tx: &steer_tx,
                version: self.negotiated.version,
            };
            let mut runtime = TurnRuntime {
                expected_id: Value::from(request_id),
                acknowledged: false,
                completion: None,
                prompt_evidence: false,
                failure_notices: Vec::new(),
                cancel_requested: false,
                cancel_deadline: None,
                steer: SteerState::new(immediate_steer_ack, steer_method),
                announced_tools: AnnouncedTools::default(),
            };
            let mut io = TurnIo {
                pending_replies: &mut pending_replies,
                on_update: &mut on_update,
            };
            self.run_prompt_loop(&context, &mut runtime, &mut steer_rx, &mut io)
                .await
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
                    return Err(DriverError::turn_timeout(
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

    async fn handle_agent_request<F>(
        &mut self,
        request: AgentRequest,
        context: &TurnContext<'_>,
        runtime: &mut TurnRuntime,
        io: &mut TurnIo<'_, F>,
    ) -> anyhow::Result<()>
    where
        F: AsyncFnMut(Value) -> anyhow::Result<()>,
    {
        let AgentRequest { id, method, params } = request;
        let in_scope =
            params.get("sessionId").and_then(Value::as_str) == Some(self.native_id.as_str());
        if method == "elicitation/create" {
            return self
                .handle_elicitation(id, params, context, runtime, io)
                .await;
        }
        if method == "session/request_permission" && in_scope && !runtime.cancel_requested {
            let params = runtime.announced_tools.complete(params);
            if let Some(reply) = delegation_permission_reply(
                self.delegation.as_ref(),
                self.negotiated.version,
                &id,
                &params,
            ) {
                runtime.prompt_evidence = true;
                self.peer.send(reply).await?;
                return Ok(());
            }
            if let Some(broker) = context.broker {
                runtime.prompt_evidence = true;
                let redacted_params = redacted_delegation_params(self.delegation.as_ref(), &params);
                match broker
                    .open_request(id, &redacted_params, self.negotiated.version)
                    .await?
                {
                    ApprovalOpening::Reply(reply) => self.peer.send(reply).await?,
                    ApprovalOpening::Pending { response } => {
                        let turn = self
                            .working_turn
                            .as_ref()
                            .map(WorkingTurn::wait_for_decision);
                        io.pending_replies
                            .push(Box::pin(wait_for_decision(response, turn)));
                    }
                    ApprovalOpening::Ignored => {}
                }
                return Ok(());
            }
        }
        if method != "session/request_permission" {
            let _ = (io.on_update)(json!({
                "sessionUpdate": "session_notice",
                "message": t!(UNSUPPORTED_CLIENT_RPC, method = method.as_str()).to_string(),
            }))
            .await;
        }
        reject_agent_request(&self.peer, id, &method).await?;
        Ok(())
    }

    async fn handle_elicitation<F>(
        &mut self,
        id: Value,
        params: Value,
        context: &TurnContext<'_>,
        runtime: &mut TurnRuntime,
        io: &mut TurnIo<'_, F>,
    ) -> anyhow::Result<()>
    where
        F: AsyncFnMut(Value) -> anyhow::Result<()>,
    {
        if !self.forms {
            reject_agent_request(&self.peer, id, "elicitation/create").await?;
        } else if let Some(reply) = crate::session_delegation::mcp_approval_elicitation_reply(
            self.delegation.as_ref(),
            &id,
            &params,
        ) {
            runtime.prompt_evidence = true;
            self.peer.send(reply).await?;
        } else if let (Some(broker), false) = (context.broker, runtime.cancel_requested) {
            let redacted_params = redacted_delegation_params(self.delegation.as_ref(), &params);
            match broker
                .open_form(id, &redacted_params, &self.native_id)
                .await?
            {
                ApprovalOpening::Reply(reply) => self.peer.send(reply).await?,
                ApprovalOpening::Pending { response } => {
                    runtime.prompt_evidence = true;
                    let turn = self
                        .working_turn
                        .as_ref()
                        .map(WorkingTurn::wait_for_decision);
                    io.pending_replies
                        .push(Box::pin(wait_for_decision(response, turn)));
                }
                ApprovalOpening::Ignored => {}
            }
        } else if parse_form(&params, &self.native_id).is_ok() {
            self.peer.send(cancel_reply(&id)).await?;
        } else {
            self.peer.send(invalid_params(&id)).await?;
        }
        Ok(())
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
        (io.on_update)(update.clone()).await?;
        runtime.announced_tools.follow(&update);
        self.controls.apply_session_update(&update);
        if context.version != Version::V2 {
            return Ok(());
        }
        let kind = update
            .get("sessionUpdate")
            .and_then(Value::as_str)
            .unwrap_or("");
        record_failure_notice(runtime, &update);
        if kind == "state_update" {
            apply_state_update(runtime, &update)?;
        } else if is_prompt_evidence(kind) {
            runtime.prompt_evidence = true;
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
