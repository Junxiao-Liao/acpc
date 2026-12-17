use std::time::Duration;

use acpc_protocol::capabilities::SessionControls;
use acpc_protocol::negotiation::{Negotiated, Version};
use acpc_protocol::rpc::{self, RpcMessage};
use anyhow::{anyhow, ensure};
use futures_util::stream::{FuturesUnordered, StreamExt};
use serde_json::{Value, json};
use tokio::sync::oneshot;
use tokio::time::{Instant, sleep_until, timeout, timeout_at};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::approvals::DecisionBroker;
use crate::approvals::broker::ApprovalOpening;
use crate::approvals::elicitation_request::{cancel_reply, invalid_params, parse_form};
use crate::orchestration::control::{SessionDelegation, SubagentControl};
use crate::peer::{Peer, reject_agent_request};
use crate::session_delegation::{delegation_permission_reply, redacted_delegation_params};
use crate::turn_queue::TurnOutcome;

pub struct Session {
    peer: Peer,
    pub negotiated: Negotiated,
    pub native_id: String,
    pub(crate) scope: Uuid,
    forms: bool,
    controls: SessionControls,
    pub(crate) delegation: Option<SessionDelegation>,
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

    pub(crate) fn attach_delegation(&mut self, delegation: SessionDelegation) {
        self.delegation = Some(delegation);
    }

    pub(crate) fn delegation_control(&self) -> Option<SubagentControl> {
        self.delegation
            .as_ref()
            .map(|delegation| delegation.control())
    }

    pub async fn set_model(&mut self, model_id: &str) -> anyhow::Result<()> {
        let model_id = model_id.trim();
        ensure!(!model_id.is_empty(), "model id must not be empty");
        let prefer_config = self.controls.model_config_id.is_some()
            || (self.controls.models.is_empty() && self.negotiated.version == Version::V2);
        if prefer_config {
            let config_id = self
                .controls
                .model_config_id
                .clone()
                .unwrap_or_else(|| "model".to_owned());
            match self.call_config_option(&config_id, model_id).await {
                Ok(response) => {
                    if let Some(echo) = model_echo(&response)
                        && echo != model_id
                    {
                        return Err(anyhow!(
                            "harness reported current model {echo} instead of {model_id}"
                        ));
                    }
                    self.controls.apply_session_response(&response);
                    self.controls.current_model = Some(model_id.to_owned());
                    return Ok(());
                }
                Err(error) if is_method_not_found(&error) => {}
                Err(error) => return Err(error),
            }
            self.peer
                .call(
                    "session/set_model",
                    json!({"sessionId": self.native_id, "modelId": model_id}),
                )
                .await?;
            self.controls.current_model = Some(model_id.to_owned());
            return Ok(());
        }
        match self
            .peer
            .call(
                "session/set_model",
                json!({"sessionId": self.native_id, "modelId": model_id}),
            )
            .await
        {
            Ok(_) => {
                self.controls.current_model = Some(model_id.to_owned());
                Ok(())
            }
            Err(error) if is_method_not_found(&error) => {
                let response = self.call_config_option("model", model_id).await?;
                if let Some(echo) = model_echo(&response)
                    && echo != model_id
                {
                    return Err(anyhow!(
                        "harness reported current model {echo} instead of {model_id}"
                    ));
                }
                self.controls.apply_session_response(&response);
                self.controls.current_model = Some(model_id.to_owned());
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    async fn call_config_option(&mut self, config_id: &str, value: &str) -> anyhow::Result<Value> {
        let params = if self.negotiated.version == Version::V2 {
            json!({
                "sessionId": self.native_id,
                "configId": config_id,
                "type": "id",
                "value": value,
            })
        } else {
            json!({
                "sessionId": self.native_id,
                "configId": config_id,
                "value": value,
            })
        };
        let native_id = self.native_id.clone();
        let mut control_updates = Vec::new();
        let response = self
            .peer
            .call_with_updates(
                "session/set_config_option",
                params,
                |update_method, update_params| {
                    if update_method != "session/update"
                        || update_params.get("sessionId").and_then(Value::as_str)
                            != Some(native_id.as_str())
                    {
                        return Ok(());
                    }
                    let Some(update) = update_params
                        .get("update")
                        .filter(|value| value.is_object())
                    else {
                        return Ok(());
                    };
                    if matches!(
                        update.get("sessionUpdate").and_then(Value::as_str),
                        Some(
                            "available_commands_update"
                                | "current_model_update"
                                | "current_mode_update"
                                | "config_option_update"
                        )
                    ) {
                        control_updates.push(update.clone());
                    }
                    Ok(())
                },
            )
            .await?;
        for update in &control_updates {
            self.controls.apply_session_update(update);
        }
        Ok(response)
    }

    pub async fn set_config_option(&mut self, config_id: &str, value: &str) -> anyhow::Result<()> {
        let config_id = config_id.trim();
        let value = value.trim();
        ensure!(
            !config_id.is_empty() && !value.is_empty(),
            "config option id and value must not be empty"
        );
        let response = self.call_config_option(config_id, value).await?;
        let returned_options = response.get("configOptions").and_then(Value::as_array);
        self.controls.apply_session_response(&response);
        if returned_options.is_none() {
            self.controls.note_config_value(config_id, value);
        }
        Ok(())
    }

    pub async fn set_thought_level(&mut self, level: &str) -> anyhow::Result<()> {
        let level = level.trim();
        ensure!(!level.is_empty(), "thought level must not be empty");
        let option = self
            .controls
            .thought_level_option()
            .cloned()
            .ok_or_else(|| anyhow!("harness does not advertise a thought level option"))?;
        ensure!(
            option.has_select_value(level),
            "thought level is not available for the active model"
        );
        self.set_config_option(&option.id, level).await
    }

    pub async fn set_mode(&mut self, mode_id: &str) -> anyhow::Result<String> {
        let mode_id = mode_id.trim();
        ensure!(!mode_id.is_empty(), "mode id must not be empty");
        let Some(option) = self.controls.mode_option().cloned() else {
            return Ok(mode_id.to_owned());
        };
        let resolved = option
            .select_options()
            .and_then(|choices| {
                acpc_protocol::approval_mode::match_requested_mode(mode_id, choices)
            })
            .unwrap_or(mode_id)
            .to_owned();
        if option.current_value_str() == Some(resolved.as_str()) {
            return Ok(resolved);
        }
        match self.set_config_option(&option.id, &resolved).await {
            Ok(()) => Ok(resolved),
            Err(error) if is_method_not_found(&error) => {
                self.peer
                    .call(
                        "session/set_mode",
                        json!({"sessionId": self.native_id, "modeId": resolved}),
                    )
                    .await?;
                self.controls.note_config_value(&option.id, &resolved);
                Ok(resolved)
            }
            Err(error) => Err(error),
        }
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
            TurnOutcome::Cancelled => Err(anyhow!("prompt cancelled")),
            TurnOutcome::Failed => Err(anyhow!("prompt failed")),
        }
    }

    pub async fn prompt_controlled(
        &mut self,
        text: &str,
        broker: Option<&DecisionBroker>,
        cancellation: CancellationToken,
        mut on_update: impl AsyncFnMut(Value) -> anyhow::Result<()>,
    ) -> anyhow::Result<TurnOutcome> {
        ensure!(!text.is_empty(), "prompt must not be empty");
        let version = self.negotiated.version;
        let mut pending_replies = FuturesUnordered::new();
        let result = timeout(Duration::from_secs(600), async {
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
            let mut cancel_requested = false;
            let mut cancel_deadline = None::<Instant>;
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
                            Err(_) => return Err(anyhow!("prompt cancellation send timed out")),
                        }
                        if let Some(broker) = broker {
                            timeout_at(deadline, broker.cancel_pending())
                                .await
                                .map_err(|_| anyhow!("prompt cancellation timed out"))??;
                        }
                        continue;
                    }
                    _ = async {
                        if let Some(deadline) = cancel_deadline {
                            sleep_until(deadline).await;
                        }
                    }, if cancel_deadline.is_some() => {
                        return Err(anyhow!("cancelled prompt did not finish"));
                    }
                };
                match message {
                    RpcMessage::Response { id, outcome } if id == expected_id => match outcome {
                        Ok(result) => {
                            if version == Version::V1 {
                                if result.get("stopReason").and_then(Value::as_str)
                                    == Some("cancelled")
                                {
                                    return Ok(TurnOutcome::Cancelled);
                                }
                                return Ok(TurnOutcome::Finished);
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
                                return Err(anyhow!(
                                    "agent returned error code {}: {}",
                                    error.code,
                                    error.message
                                ));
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
                            } else if let (Some(broker), false) = (broker, cancel_requested) {
                                let redacted_params =
                                    redacted_delegation_params(self.delegation.as_ref(), &params);
                                match broker
                                    .open_form(id, &redacted_params, &self.native_id)
                                    .await?
                                {
                                    ApprovalOpening::Reply(reply) => self.peer.send(reply).await?,
                                    ApprovalOpening::Pending {
                                        decision_id,
                                        response,
                                    } => {
                                        prompt_evidence = true;
                                        pending_replies.push(wait_for_decision(
                                            broker,
                                            decision_id,
                                            response,
                                        ));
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
                                ApprovalOpening::Pending {
                                    decision_id,
                                    response,
                                } => {
                                    pending_replies.push(wait_for_decision(
                                        broker,
                                        decision_id,
                                        response,
                                    ));
                                }
                                ApprovalOpening::Ignored => {}
                            }
                        } else {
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
                        if kind == "state_update" {
                            match update.get("state").and_then(Value::as_str) {
                                Some("running" | "requires_action") => {
                                    prompt_evidence = true;
                                }
                                Some("idle") if prompt_evidence => {
                                    match update.get("stopReason").and_then(Value::as_str) {
                                        Some("cancelled") => {
                                            completion = Some(TurnOutcome::Cancelled);
                                        }
                                        Some("error") => {
                                            return Err(anyhow!("agent reported prompt error"));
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
        })
        .await;
        let primary = match result {
            Ok(result) => result,
            Err(_) => Err(anyhow!("prompt timed out")),
        };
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

async fn wait_for_decision(
    broker: &DecisionBroker,
    decision_id: Uuid,
    mut response: oneshot::Receiver<Value>,
) -> anyhow::Result<Option<Value>> {
    match timeout(Duration::from_secs(60), &mut response).await {
        Ok(value) => Ok(value.ok()),
        Err(_) => {
            broker.cancel_decision(decision_id).await?;
            Ok(response.await.ok())
        }
    }
}

fn model_echo(response: &Value) -> Option<String> {
    if let Some(current) = response
        .get("models")
        .and_then(|models| models.get("currentModelId"))
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
    {
        return Some(current.to_owned());
    }
    response
        .get("configOptions")
        .and_then(Value::as_array)?
        .iter()
        .filter(|option| {
            let category = option.get("category").and_then(Value::as_str).unwrap_or("");
            let id = option
                .get("id")
                .or_else(|| option.get("configId"))
                .and_then(Value::as_str)
                .unwrap_or("");
            category.eq_ignore_ascii_case("model")
                || (category.is_empty() && id.eq_ignore_ascii_case("model"))
        })
        .find_map(|option| {
            option
                .get("currentValue")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
        })
}

fn is_method_not_found(error: &anyhow::Error) -> bool {
    error.to_string().contains("-32601")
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
