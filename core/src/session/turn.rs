use acpc_protocol::orchestration::FailureKind;
use std::collections::HashSet;

use super::announced_tools::AnnouncedTools;
use super::steer::SteerState;
use super::{
    AGENT_PROMPT_ERROR, AGENT_REFUSED_PROMPT, AGENT_STOPPED_WITH_ERROR, CancellationToken,
    DecisionBroker, Failure, FuturesUnordered, Instant, Received, RpcMessage, Session,
    SteerOutcome, StreamExt, TurnOutcome, Value, Version, mpsc, rpc, sleep_until, t,
};
use crate::failure::{failure_in_answer, failure_in_notice};
use crate::orchestration::projection::message_content::{chunk_text, full_text};

pub(super) type PendingDecision =
    std::pin::Pin<Box<dyn std::future::Future<Output = anyhow::Result<Option<Value>>> + Send>>;

pub(super) struct TurnRuntime {
    pub(super) expected_id: Value,
    pub(super) acknowledged: bool,
    pub(super) completion: Option<TurnOutcome>,
    pub(super) prompt_evidence: bool,
    pub(super) has_agent_message: bool,
    pub(super) failure_notices: Vec<String>,
    pub(super) went_on_after_notice: bool,
    pub(super) refusals_told: HashSet<String>,
    pub(super) cancel_requested: bool,
    pub(super) cancel_deadline: Option<Instant>,
    pub(super) steer: SteerState,
    pub(super) announced_tools: AnnouncedTools,
}

pub(super) struct TurnContext<'a> {
    pub(super) broker: Option<&'a DecisionBroker>,
    pub(super) unattended_permission: Option<super::UnattendedPermission>,
    pub(super) cancellation: &'a CancellationToken,
    pub(super) steer_tx: Option<&'a mpsc::UnboundedSender<SteerOutcome>>,
    pub(super) version: Version,
}

pub(super) struct TurnIo<'a, F>
where
    F: AsyncFnMut(Value) -> anyhow::Result<()>,
{
    pub(super) pending_replies: &'a mut FuturesUnordered<PendingDecision>,
    pub(super) on_update: &'a mut F,
}

pub(super) enum PromptEvent {
    Message(RpcMessage),
    Notice(String),
    Ignored,
    Steer(String),
    SteerClosed,
    CancelRequested,
    CancelDeadline,
    SteerDeadline,
}

pub(super) struct AgentRequest {
    pub(super) id: Value,
    pub(super) method: String,
    pub(super) params: Value,
}

impl Session {
    pub(super) async fn next_prompt_event(
        &mut self,
        pending_replies: &mut FuturesUnordered<PendingDecision>,
        steer_rx: &mut Option<&mut mpsc::UnboundedReceiver<String>>,
        context: &TurnContext<'_>,
        runtime: &TurnRuntime,
    ) -> anyhow::Result<PromptEvent> {
        let event = tokio::select! {
            received = self.peer.receive() => match received? {
                Received::Rpc(message) => PromptEvent::Message(message),
                Received::Notice(notice) => PromptEvent::Notice(notice),
            },
            reply = pending_replies.next(), if !pending_replies.is_empty() => {
                if let Some(reply) = reply.transpose()?.flatten() {
                    self.peer.send(reply).await?;
                }
                PromptEvent::Ignored
            }
            steer_text = async {
                if let Some(receiver) = steer_rx.as_mut() {
                    receiver.recv().await
                } else {
                    std::future::pending().await
                }
            } => {
                match steer_text {
                    Some(text) => PromptEvent::Steer(text),
                    None => PromptEvent::SteerClosed,
                }
            }
            _ = context.cancellation.cancelled(), if !runtime.cancel_requested => {
                PromptEvent::CancelRequested
            }
            _ = async {
                if let Some(deadline) = runtime.cancel_deadline {
                    sleep_until(deadline).await;
                }
            }, if runtime.cancel_deadline.is_some() => {
                PromptEvent::CancelDeadline
            }
            _ = async {
                if let Some(deadline) = runtime.steer.deadline() {
                    sleep_until(deadline).await;
                }
            }, if runtime.steer.deadline().is_some() => {
                PromptEvent::SteerDeadline
            }
        };
        Ok(event)
    }
}

pub(super) fn prompt_response_effect(
    runtime: &mut TurnRuntime,
    version: Version,
    outcome: Result<Value, rpc::RpcError>,
) -> anyhow::Result<Option<TurnOutcome>> {
    match outcome {
        Ok(result) => {
            if version == Version::V1 {
                return match result.get("stopReason").and_then(Value::as_str) {
                    Some("cancelled") => Ok(Some(TurnOutcome::Cancelled)),
                    Some("error") => Err(stop_failure(
                        "error",
                        &result,
                        runtime,
                        t!(AGENT_STOPPED_WITH_ERROR).to_string(),
                    )),
                    Some("refusal") => Err(Failure::error(
                        FailureKind::Failed,
                        t!(AGENT_REFUSED_PROMPT).to_string(),
                    )),
                    _ => Ok(Some(TurnOutcome::Finished)),
                };
            }
            runtime.acknowledged = true;
        }
        Err(error) => {
            if runtime.cancel_requested && error.code == -32800 {
                if version == Version::V1 || !runtime.prompt_evidence {
                    return Ok(Some(TurnOutcome::Cancelled));
                }
                runtime.acknowledged = true;
            } else {
                let detail = crate::peer::format_rpc_error(&error);
                return Err(failure_in_answer(&error, detail).into());
            }
        }
    }
    Ok(None)
}

pub(super) fn record_failure_notice(runtime: &mut TurnRuntime, update: &Value) {
    if let Some(notice) = failure_notice(update) {
        runtime.failure_notices.retain(|known| *known != notice);
        runtime.failure_notices.push(notice);
        if runtime.failure_notices.len() > 4 {
            runtime.failure_notices.remove(0);
        }
        runtime.went_on_after_notice = false;
    } else if shows_work_of_the_agent(update) {
        runtime.went_on_after_notice = true;
    }
}

fn shows_work_of_the_agent(update: &Value) -> bool {
    update
        .get("sessionUpdate")
        .and_then(Value::as_str)
        .is_some_and(|kind| is_prompt_evidence(kind) && !kind.starts_with("user_message"))
}

pub(super) fn apply_state_update(runtime: &mut TurnRuntime, update: &Value) -> anyhow::Result<()> {
    match update.get("state").and_then(Value::as_str) {
        Some("running" | "requires_action") => {
            runtime.prompt_evidence = true;
            runtime.completion = None;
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
            return Err(stop_failure(stop_reason, update, runtime, fallback));
        }
        Some("idle") if runtime.prompt_evidence => {
            match update.get("stopReason").and_then(Value::as_str) {
                Some("cancelled") => {
                    runtime.completion = Some(TurnOutcome::Cancelled);
                }
                Some(_) => {
                    runtime.completion = Some(TurnOutcome::Finished);
                }
                None if runtime.has_agent_message && !runtime.announced_tools.has_open_calls() => {
                    runtime.completion = Some(TurnOutcome::Finished);
                }
                None => {}
            }
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn has_non_empty_message(update: &Value) -> bool {
    match update.get("sessionUpdate").and_then(Value::as_str) {
        Some("agent_message_chunk") => {
            chunk_text(update).is_some_and(|text| !text.trim().is_empty())
        }
        Some("agent_message") => update
            .get("content")
            .is_some_and(|content| !full_text(content).trim().is_empty()),
        _ => false,
    }
}

pub(crate) fn failure_notice(update: &Value) -> Option<String> {
    if update.get("sessionUpdate").and_then(Value::as_str) != Some("notice") {
        return None;
    }
    if update.get("severity").and_then(Value::as_str) == Some("info") {
        return None;
    }
    let field = |key| {
        update
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
    };
    let title = field("title");
    let message = field("message");
    let description = field("description");
    let head = title.or(message)?;
    let detail = description
        .or_else(|| title.and(message))
        .filter(|text| *text != head);
    match detail {
        Some(detail) => Some(format!("{head} — {detail}")),
        None => Some(head.to_owned()),
    }
}

fn stop_failure(
    stop_reason: &str,
    stopped: &Value,
    runtime: &TurnRuntime,
    fallback: String,
) -> anyhow::Error {
    let named = stopped
        .get("error")
        .and_then(|error| serde_json::from_value::<rpc::RpcError>(error.clone()).ok())
        .map(|error| failure_in_answer(&error, crate::peer::format_rpc_error(&error)));
    let failure = match (named, runtime.failure_notices.last()) {
        (Some(named), _) if named.kind != FailureKind::Failed => named,
        (_, Some(notice)) if !runtime.went_on_after_notice => {
            failure_in_notice(Some(stop_reason), notice)
        }
        (Some(named), _) => named,
        (None, Some(notice)) => Failure::new(FailureKind::Failed, notice.clone()),
        (None, None) => Failure::new(FailureKind::Failed, fallback),
    };
    failure.into()
}

pub(crate) fn is_prompt_evidence(kind: &str) -> bool {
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
