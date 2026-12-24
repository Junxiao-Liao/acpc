use std::collections::VecDeque;
use std::time::Duration;

use acpc_protocol::capabilities::SessionControls;
use acpc_protocol::negotiation::{Negotiated, Version};
use acpc_protocol::rpc::{self, RpcMessage};
use anyhow::ensure;
use futures_util::stream::{FuturesUnordered, StreamExt};
use rust_i18n::t;
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, sleep_until, timeout, timeout_at};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::approvals::DecisionBroker;
use crate::approvals::broker::ApprovalOpening;
use crate::approvals::elicitation_request::{cancel_reply, invalid_params, parse_form};
use crate::driver_error::DriverError;
use crate::orchestration::control::{SessionDelegation, SubagentControl};
use crate::peer::{Peer, reject_agent_request};
use crate::session_delegation::{delegation_permission_reply, redacted_delegation_params};
use crate::turn_queue::TurnOutcome;
use strings::{
    AGENT_PROMPT_ERROR, AGENT_REFUSED_PROMPT, AGENT_STOPPED_WITH_ERROR,
    CANCELLED_PROMPT_UNFINISHED, PROMPT_CANCEL_SEND_TIMED_OUT, PROMPT_CANCEL_TIMED_OUT,
    PROMPT_CANCELLED, PROMPT_EMPTY, PROMPT_FAILED, UNSUPPORTED_CLIENT_RPC,
};

mod strings;

const STEER_RESPONSE_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub(crate) enum SteerOutcome {
    Accepted(String),
    Idle(String),
    Rejected(String),
}

pub(crate) struct PromptSteering {
    pub(crate) requests: mpsc::UnboundedReceiver<String>,
    pub(crate) outcomes: mpsc::UnboundedSender<SteerOutcome>,
}

impl PromptSteering {
    pub(crate) fn new(
        requests: mpsc::UnboundedReceiver<String>,
        outcomes: mpsc::UnboundedSender<SteerOutcome>,
    ) -> Self {
        Self { requests, outcomes }
    }
}

pub struct Session {
    pub(crate) peer: Peer,
    pub negotiated: Negotiated,
    pub native_id: String,
    pub(crate) scope: Uuid,
    forms: bool,
    pub(crate) controls: SessionControls,
    pub(crate) delegation: Option<SessionDelegation>,
    pub(crate) approval_policy: Option<String>,
}

impl Session {
    pub(crate) fn new(peer: Peer, negotiated: Negotiated, native_id: String, forms: bool) -> Self {
        Self {
            peer,
            negotiated,
            native_id,
            scope: Uuid::new_v4(),
            forms,
            controls: SessionControls::default(),
            delegation: None,
            approval_policy: None,
        }
    }

    pub(crate) fn with_controls(mut self, response: &Value) -> Self {
        self.controls.apply_session_response(response);
        self
    }

    pub(crate) fn with_control_updates(mut self, updates: &[Value]) -> Self {
        for update in updates {
            self.controls.apply_session_update(update);
        }
        self
    }

    pub fn controls(&self) -> &SessionControls {
        &self.controls
    }

    pub(crate) fn uses_forms(&self) -> bool {
        self.forms
    }

    pub fn approval_policy(&self) -> Option<&str> {
        self.approval_policy.as_deref()
    }

    pub(crate) fn attach_delegation(&mut self, delegation: SessionDelegation) {
        self.delegation = Some(delegation);
    }

    pub(crate) fn detach_delegation(&mut self) {
        self.delegation = None;
    }

    pub async fn receive_idle_update(&mut self) -> anyhow::Result<Option<Value>> {
        match self.peer.receive().await? {
            RpcMessage::Notification { method, params }
                if method == "session/update"
                    && params.get("sessionId").and_then(Value::as_str)
                        == Some(self.native_id.as_str()) =>
            {
                let Some(update) = params.get("update").filter(|value| value.is_object()) else {
                    return Ok(None);
                };
                self.controls.apply_session_update(update);
                Ok(Some(update.clone()))
            }
            RpcMessage::Request { id, method, .. } => {
                reject_agent_request(&self.peer, id, &method).await?;
                Ok(None)
            }
            _ => Ok(None),
        }
    }

    pub(crate) fn delegation_control(&self) -> Option<SubagentControl> {
        self.delegation
            .as_ref()
            .map(|delegation| delegation.control())
    }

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
        self.prompt_controlled_inner(text, broker, cancellation, on_update, None, None)
            .await
    }

    pub(crate) async fn prompt_controlled_with_steering(
        &mut self,
        text: &str,
        broker: Option<&DecisionBroker>,
        cancellation: CancellationToken,
        on_update: impl AsyncFnMut(Value) -> anyhow::Result<()>,
        steer_rx: Option<&mut mpsc::UnboundedReceiver<String>>,
        steer_tx: Option<mpsc::UnboundedSender<SteerOutcome>>,
    ) -> anyhow::Result<TurnOutcome> {
        self.prompt_controlled_inner(text, broker, cancellation, on_update, steer_rx, steer_tx)
            .await
    }

    async fn prompt_controlled_inner(
        &mut self,
        text: &str,
        broker: Option<&DecisionBroker>,
        cancellation: CancellationToken,
        mut on_update: impl AsyncFnMut(Value) -> anyhow::Result<()>,
        mut steer_rx: Option<&mut mpsc::UnboundedReceiver<String>>,
        steer_tx: Option<mpsc::UnboundedSender<SteerOutcome>>,
    ) -> anyhow::Result<TurnOutcome> {
        ensure!(!text.is_empty(), t!(PROMPT_EMPTY).to_string());
        if let Some(broker) = broker {
            broker.set_native_auto(self.controls.supports_native_auto_mode());
        }
        let version = self.negotiated.version;
        let mut pending_replies = FuturesUnordered::new();
        let primary = async {
            let request_id = self
                .peer
                .start_request(
                    "session/prompt",
                    json!({"sessionId":self.native_id,"prompt":[{"type":"text","text":text}]}),
                )
                .await?;
            let expected_id = Value::from(request_id);
            let mut acknowledged = false;
            let mut completion = None::<TurnOutcome>;
            let mut prompt_evidence = false;
            let mut failure_notices = Vec::<String>::new();
            let immediate_steer_ack = !self.negotiated.capabilities.mid_turn_steer
                && self.negotiated.capabilities.mid_turn_prompts;
            let steer_method = if self.negotiated.capabilities.mid_turn_steer {
                "session/steer"
            } else {
                "session/prompt"
            };
            let mut cancel_requested = false;
            let mut cancel_deadline = None::<Instant>;
            let mut steer_inflight = None::<(Value, String, Instant)>;
            let mut steer_waiting = VecDeque::<String>::new();
            loop {
                if version == Version::V2
                    && acknowledged
                    && let Some(outcome) = completion
                {
                    return Ok(outcome);
                }
                let message = tokio::select! {
                    message = self.peer.receive() => message?,
                    reply = pending_replies.next(), if !pending_replies.is_empty() => {
                        if let Some(reply) = reply.transpose()?.flatten() {
                            self.peer.send(reply).await?;
                        }
                        continue;
                    }
                    steer_text = async {
                        if let Some(receiver) = steer_rx.as_mut() {
                            receiver.recv().await
                        } else {
                            std::future::pending().await
                        }
                    } => {
                        let Some(text) = steer_text else {
                            steer_rx = None;
                            continue;
                        };
                        if !immediate_steer_ack && steer_inflight.is_some() {
                            steer_waiting.push_back(text);
                            continue;
                        }
                        match start_steer_request(&mut self.peer, &self.native_id, &text, steer_method).await {
                            Ok(id) if immediate_steer_ack => {
                                let _ = id;
                                report_steer(&steer_tx, SteerOutcome::Accepted(text));
                            }
                            Ok(id) => {
                                steer_inflight = Some((
                                    Value::from(id),
                                    text,
                                    Instant::now() + STEER_RESPONSE_TIMEOUT,
                                ));
                            }
                            Err(_) => report_steer(&steer_tx, SteerOutcome::Rejected(text)),
                        }
                        continue;
                    }
                    _ = cancellation.cancelled(), if !cancel_requested => {
                        cancel_requested = true;
                        let deadline = Instant::now() + Duration::from_secs(5);
                        cancel_deadline = Some(deadline);
                        let cancel = rpc::notification(
                            "session/cancel",
                            json!({"sessionId":self.native_id}),
                        );
                        match timeout_at(deadline, self.peer.send(cancel)).await {
                            Ok(Ok(())) => {}
                            Ok(Err(error)) => return Err(error),
                            Err(_) => {
                                return Err(DriverError::turn_timeout(
                                    t!(PROMPT_CANCEL_SEND_TIMED_OUT).to_string(),
                                ));
                            }
                        }
                        if let Some(broker) = broker {
                            timeout_at(deadline, broker.cancel_pending())
                                .await
                                .map_err(|_| {
                                    DriverError::turn_timeout(t!(PROMPT_CANCEL_TIMED_OUT).to_string())
                                })??;
                        }
                        continue;
                    }
                    _ = async {
                        if let Some(deadline) = cancel_deadline {
                            sleep_until(deadline).await;
                        }
                    }, if cancel_deadline.is_some() => {
                        return Err(DriverError::turn_timeout(
                                t!(CANCELLED_PROMPT_UNFINISHED).to_string(),
                            ));
                    }
                    _ = async {
                        if let Some((_, _, deadline)) = steer_inflight.as_ref() {
                            sleep_until(*deadline).await;
                        }
                    }, if steer_inflight.is_some() => {
                        let Some((_, text, _)) = steer_inflight.take() else {
                            continue;
                        };
                        report_steer(&steer_tx, SteerOutcome::Rejected(text));
                        if let Some(next) = steer_waiting.pop_front() {
                            match start_steer_request(
                                &mut self.peer,
                                &self.native_id,
                                &next,
                                steer_method,
                            )
                            .await
                            {
                                Ok(id) => {
                                    steer_inflight = Some((
                                        Value::from(id),
                                        next,
                                        Instant::now() + STEER_RESPONSE_TIMEOUT,
                                    ));
                                }
                                Err(_) => report_steer(&steer_tx, SteerOutcome::Rejected(next)),
                            }
                        }
                        continue;
                    }
                };
                match message {
                    RpcMessage::Response { id, outcome }
                        if steer_inflight
                            .as_ref()
                            .is_some_and(|(expected, _, _)| expected == &id) =>
                    {
                        let Some((_, text, _)) = steer_inflight.take() else {
                            continue;
                        };
                        let accepted = outcome
                            .as_ref()
                            .ok()
                            .and_then(|result| result.get("accepted"))
                            .and_then(Value::as_bool)
                            == Some(true)
                            && outcome
                                .as_ref()
                                .ok()
                                .and_then(|result| result.get("mode"))
                                .and_then(Value::as_str)
                                == Some("steered");
                        let idle = outcome
                            .as_ref()
                            .ok()
                            .and_then(|result| result.get("mode"))
                            .and_then(Value::as_str)
                            == Some("idle");
                        if accepted {
                            report_steer(&steer_tx, SteerOutcome::Accepted(text));
                        } else if idle {
                            report_steer(&steer_tx, SteerOutcome::Idle(text));
                        } else {
                            report_steer(&steer_tx, SteerOutcome::Rejected(text));
                        }
                        if let Some(next) = steer_waiting.pop_front() {
                            match start_steer_request(
                                &mut self.peer,
                                &self.native_id,
                                &next,
                                steer_method,
                            )
                            .await
                            {
                                Ok(id) => {
                                    steer_inflight = Some((
                                        Value::from(id),
                                        next,
                                        Instant::now() + STEER_RESPONSE_TIMEOUT,
                                    ));
                                }
                                Err(_) => report_steer(&steer_tx, SteerOutcome::Rejected(next)),
                            }
                        }
                    }
                    RpcMessage::Response { id, outcome } if id == expected_id => match outcome {
                        Ok(result) => {
                            if version == Version::V1 {
                                return match result.get("stopReason").and_then(Value::as_str) {
                                    Some("cancelled") => Ok(TurnOutcome::Cancelled),
                                    Some("error") => {
                                        Err(DriverError::transient(
                                            t!(AGENT_STOPPED_WITH_ERROR).to_string(),
                                        ))
                                    }
                                    Some("refusal") => {
                                        Err(DriverError::transient(
                                            t!(AGENT_REFUSED_PROMPT).to_string(),
                                        ))
                                    }
                                    _ => Ok(TurnOutcome::Finished),
                                };
                            }
                            acknowledged = true;
                        }
                        Err(error) => {
                            if cancel_requested && error.code == -32800 {
                                if version == Version::V1 || !prompt_evidence {
                                    return Ok(TurnOutcome::Cancelled);
                                }
                                acknowledged = true;
                            } else {
                                return Err(DriverError::transient(crate::peer::format_rpc_error(
                                    &error,
                                )));
                            }
                        }
                    },
                    RpcMessage::Response { .. } => {}
                    RpcMessage::Request { id, method, params } => {
                        let in_scope = params.get("sessionId").and_then(Value::as_str)
                            == Some(self.native_id.as_str());
                        if method == "elicitation/create" {
                            if !self.forms {
                                reject_agent_request(&self.peer, id, &method).await?;
                            } else if let Some(reply) = crate::session_delegation::mcp_approval_elicitation_reply(
                                self.delegation.as_ref(),
                                &id,
                                &params,
                            ) {
                                prompt_evidence = true;
                                self.peer.send(reply).await?;
                            } else if let (Some(broker), false) = (broker, cancel_requested) {
                                let redacted_params =
                                    redacted_delegation_params(self.delegation.as_ref(), &params);
                                match broker
                                    .open_form(id, &redacted_params, &self.native_id)
                                    .await?
                                {
                                    ApprovalOpening::Reply(reply) => self.peer.send(reply).await?,
                                    ApprovalOpening::Pending { response } => {
                                        prompt_evidence = true;
                                        pending_replies.push(wait_for_decision(response));
                                    }
                                    ApprovalOpening::Ignored => {}
                                }
                            } else if parse_form(&params, &self.native_id).is_ok() {
                                self.peer.send(cancel_reply(id)).await?;
                            } else {
                                self.peer.send(invalid_params(id)).await?;
                            }
                        } else if method == "session/request_permission"
                            && in_scope
                            && !cancel_requested
                            && let Some(reply) = delegation_permission_reply(
                                self.delegation.as_ref(),
                                self.negotiated.version,
                                &id,
                                &params,
                            )
                        {
                            prompt_evidence = true;
                            self.peer.send(reply).await?;
                        } else if let (Some(broker), true) = (
                            broker,
                            method == "session/request_permission" && in_scope && !cancel_requested,
                        ) {
                            prompt_evidence = true;
                            let redacted_params =
                                redacted_delegation_params(self.delegation.as_ref(), &params);
                            match broker
                                .open_request(id, &redacted_params, self.negotiated.version)
                                .await?
                            {
                                ApprovalOpening::Reply(reply) => self.peer.send(reply).await?,
                                ApprovalOpening::Pending { response } => {
                                    pending_replies.push(wait_for_decision(response));
                                }
                                ApprovalOpening::Ignored => {}
                            }
                        } else {
                            if method != "session/request_permission" {
                                let _ = on_update(json!({
                                    "sessionUpdate": "session_notice",
                                    "message": t!(UNSUPPORTED_CLIENT_RPC, method = method.as_str()).to_string(),
                                }))
                                .await;
                            }
                            reject_agent_request(&self.peer, id, &method).await?;
                        }
                    }
                    RpcMessage::Notification { method, params } => {
                        if method == "$/cancel_request" {
                            if let (Some(broker), Some(request_id)) =
                                (broker, params.get("requestId"))
                            {
                                broker.cancel_rpc_request(request_id).await?;
                            }
                            continue;
                        }
                        if method != "session/update" {
                            continue;
                        }
                        if params.get("sessionId").and_then(Value::as_str)
                            != Some(self.native_id.as_str())
                        {
                            continue;
                        }
                        let Some(update) = params.get("update").filter(|value| value.is_object())
                        else {
                            continue;
                        };
                        on_update(update.clone()).await?;
                        self.controls.apply_session_update(update);
                        if version != Version::V2 {
                            continue;
                        }
                        let kind = update
                            .get("sessionUpdate")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        if let Some(notice) = failure_notice(update)
                            && !failure_notices.iter().any(|existing| existing == &notice)
                        {
                            failure_notices.push(notice);
                            if failure_notices.len() > 4 {
                                failure_notices.remove(0);
                            }
                        }
                        if kind == "state_update" {
                            match update.get("state").and_then(Value::as_str) {
                                Some("running" | "requires_action") => {
                                    prompt_evidence = true;
                                }
                                Some("idle")
                                    if matches!(
                                        update.get("stopReason").and_then(Value::as_str),
                                        Some("error" | "refusal")
                                    ) =>
                                {
                                    let stop_reason = update
                                        .get("stopReason")
                                        .and_then(Value::as_str)
                                        .unwrap_or("error");
                                    let fallback = if stop_reason == "refusal" {
                                        t!(AGENT_REFUSED_PROMPT).to_string()
                                    } else {
                                        t!(AGENT_PROMPT_ERROR).to_string()
                                    };
                                    return Err(DriverError::transient(stop_failure_detail(
                                        update,
                                        &failure_notices,
                                        fallback,
                                    )));
                                }
                                Some("idle") if prompt_evidence => {
                                    match update.get("stopReason").and_then(Value::as_str) {
                                        Some("cancelled") => {
                                            completion = Some(TurnOutcome::Cancelled);
                                        }
                                        Some(_) | None => {
                                            completion = Some(TurnOutcome::Finished);
                                        }
                                    }
                                }
                                _ => {}
                            }
                        } else if is_prompt_evidence(kind) {
                            prompt_evidence = true;
                        }
                    }
                }
            }
        }
        .await;
        let cancellation = match broker {
            Some(broker) => broker.cancel_pending().await,
            None => Ok(()),
        };
        let mut drain_error = None;
        if primary.is_ok() {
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
        }
        let primary = primary?;
        cancellation?;
        match drain_error {
            Some(error) => Err(error),
            None => Ok(primary),
        }
    }

    pub async fn shutdown(self) {
        if let Some(control) = self.delegation_control() {
            control.shutdown_children().await;
        }
        self.peer.shutdown().await;
    }
}

async fn start_steer_request(
    peer: &mut Peer,
    session_id: &str,
    text: &str,
    method: &str,
) -> anyhow::Result<u64> {
    peer.start_request(
        method,
        json!({
            "sessionId": session_id,
            "prompt": [{"type":"text","text":text}],
        }),
    )
    .await
}

fn report_steer(sender: &Option<mpsc::UnboundedSender<SteerOutcome>>, outcome: SteerOutcome) {
    if let Some(sender) = sender {
        let _ = sender.send(outcome);
    }
}

async fn wait_for_decision(response: oneshot::Receiver<Value>) -> anyhow::Result<Option<Value>> {
    Ok(response.await.ok())
}

fn failure_notice(update: &Value) -> Option<String> {
    if update.get("sessionUpdate").and_then(Value::as_str) != Some("notice") {
        return None;
    }
    if update.get("severity").and_then(Value::as_str) == Some("info") {
        return None;
    }
    let title = update
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if title.is_empty() {
        return None;
    }
    let description = update
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if description.is_empty() {
        Some(title.to_owned())
    } else {
        Some(format!("{title} — {description}"))
    }
}

fn stop_failure_detail(update: &Value, notices: &[String], fallback: String) -> String {
    if let Some(notice) = notices.last() {
        return notice.clone();
    }
    if let Some(error) = update.get("error")
        && let Ok(error) = serde_json::from_value::<rpc::RpcError>(error.clone())
    {
        return crate::peer::format_rpc_error(&error);
    }
    fallback
}

fn is_prompt_evidence(kind: &str) -> bool {
    matches!(
        kind,
        "user_message"
            | "user_message_chunk"
            | "agent_message"
            | "agent_message_chunk"
            | "agent_thought"
            | "agent_thought_chunk"
            | "tool_call"
            | "tool_call_update"
            | "tool_call_content_chunk"
            | "terminal_update"
            | "terminal_output_chunk"
            | "plan_update"
            | "plan_removed"
    )
}
