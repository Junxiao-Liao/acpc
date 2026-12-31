use std::sync::Arc;

use acpc_core::LiveSession;
use acpc_protocol::approvals::PermissionDecision;
use acpc_protocol::elicitation::FormDecision;
use acpc_protocol::remote_work::{BridgeServerMessage, DEEP_RESEARCH_CAPABILITY, SWARM_CAPABILITY};
use axum::http::StatusCode;
use serde_json::Value;
use serde_json::json;
use tokio::sync::oneshot;
use uuid::Uuid;

use super::store::{BridgedState, RemoteWorks, WorkBackend, WorkEntry};
use super::strings::{
    CANCEL_FAILED, DECISION_FAILED, FORM_ENCODING_FAILED, FORM_FAILED,
    HOSTED_WORK_HARNESS_SWITCHING_UNAVAILABLE, INVALID_COMMAND, MODE_CHANGE_REJECTED,
    MODEL_CHANGE_REJECTED, SINGLE_TIER_EFFORT_CONTROL, SINGLE_TIER_MODEL_CONTROL,
    THOUGHT_LEVEL_CHANGE_REJECTED,
};
use super::strings::{
    INVALID_REMOTE_COMMAND, REMOTE_PEER_NO_BOARDS, REMOTE_PEER_NO_RESEARCH,
    REMOTE_WORK_DISCONNECTED, REMOTE_WORK_NOT_FOUND,
};
use crate::mutation::commit;
use crate::strings::{FORM_UNAVAILABLE, PROMPT_NOT_ACCEPTED};
use crate::{ApiError, DetailedError};

enum Target {
    Bridged(
        Arc<BridgedState>,
        Uuid,
        oneshot::Receiver<Result<Value, DetailedError>>,
    ),
    Hosted(LiveSession),
}

impl RemoteWorks {
    pub(super) async fn dispatch(
        &self,
        owner: &str,
        id: Uuid,
        command: BridgeServerMessage,
    ) -> Result<Value, DetailedError> {
        let target = {
            let works = self.inner.works.lock().await;
            let entry = works
                .get(&id)
                .filter(|entry| entry.owner == owner)
                .ok_or(ApiError(StatusCode::NOT_FOUND, REMOTE_WORK_NOT_FOUND))?;
            if let Some((capability, refusal)) = needed_capability(&command)
                && !entry.summary.offers(capability)
            {
                return Err(ApiError(StatusCode::CONFLICT, refusal).into());
            }
            resolve_target(entry, &command)?
        };
        self.dispatch_target(owner, id, target, command).await
    }

    async fn dispatch_target(
        &self,
        owner: &str,
        id: Uuid,
        target: Target,
        command: BridgeServerMessage,
    ) -> Result<Value, DetailedError> {
        match target {
            Target::Bridged(state, request_id, rx) => {
                bridge_rpc(state, request_id, rx, command).await
            }
            Target::Hosted(session) => {
                let works = self.clone();
                let owner = owner.to_owned();
                commit(async move { works.hosted_dispatch(&owner, id, session, command).await })
                    .await
            }
        }
    }
}

fn needed_capability(command: &BridgeServerMessage) -> Option<(&'static str, &'static str)> {
    match command {
        BridgeServerMessage::SubmitPrompt {
            research: Some(_), ..
        } => Some((DEEP_RESEARCH_CAPABILITY, REMOTE_PEER_NO_RESEARCH)),
        BridgeServerMessage::ListBoards { .. }
        | BridgeServerMessage::ReadBoard { .. }
        | BridgeServerMessage::PostToBoard { .. } => {
            Some((SWARM_CAPABILITY, REMOTE_PEER_NO_BOARDS))
        }
        _ => None,
    }
}

fn resolve_target_sync(entry: &WorkEntry) -> Option<LiveSession> {
    match &entry.backend {
        WorkBackend::Hosted { session, .. } => Some(session.clone()),
        WorkBackend::Bridged(_) => None,
    }
}

fn resolve_target(entry: &WorkEntry, command: &BridgeServerMessage) -> Result<Target, ApiError> {
    if let Some(session) = resolve_target_sync(entry) {
        return Ok(Target::Hosted(session));
    }
    let WorkBackend::Bridged(bridged) = &entry.backend else {
        return Err(ApiError(StatusCode::NOT_FOUND, REMOTE_WORK_NOT_FOUND));
    };
    bridged_target(&bridged.state, command)
}

fn bridged_target(
    state: &Arc<BridgedState>,
    command: &BridgeServerMessage,
) -> Result<Target, ApiError> {
    let Some(request_id) = bridge_command_request_id(command) else {
        return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_REMOTE_COMMAND));
    };
    let answer = state.expect_reply(request_id);
    Ok(Target::Bridged(Arc::clone(state), request_id, answer))
}

async fn bridge_rpc(
    state: Arc<BridgedState>,
    request_id: Uuid,
    rx: oneshot::Receiver<Result<Value, DetailedError>>,
    command: BridgeServerMessage,
) -> Result<Value, DetailedError> {
    if state.outbound.send(command).await.is_err() {
        drop(state.take_pending(request_id));
        return Err(ApiError(StatusCode::GONE, REMOTE_WORK_DISCONNECTED).into());
    }
    rx.await
        .unwrap_or_else(|_| Err(ApiError(StatusCode::GONE, REMOTE_WORK_DISCONNECTED).into()))
}

fn bridge_command_request_id(command: &BridgeServerMessage) -> Option<Uuid> {
    match command {
        BridgeServerMessage::SubmitPrompt { request_id, .. }
        | BridgeServerMessage::CancelTurn { request_id, .. }
        | BridgeServerMessage::ResolvePermission { request_id, .. }
        | BridgeServerMessage::ResolveForm { request_id, .. }
        | BridgeServerMessage::GetForm { request_id, .. }
        | BridgeServerMessage::SwitchHarness { request_id, .. }
        | BridgeServerMessage::SetModel { request_id, .. }
        | BridgeServerMessage::SetThoughtLevel { request_id, .. }
        | BridgeServerMessage::SetMode { request_id, .. }
        | BridgeServerMessage::SearchFiles { request_id, .. }
        | BridgeServerMessage::ListBoards { request_id }
        | BridgeServerMessage::ReadBoard { request_id, .. }
        | BridgeServerMessage::PostToBoard { request_id, .. } => Some(*request_id),
        BridgeServerMessage::Registered { .. } | BridgeServerMessage::Close => None,
    }
}

impl RemoteWorks {
    async fn hosted_dispatch(
        &self,
        owner: &str,
        id: Uuid,
        session: LiveSession,
        command: BridgeServerMessage,
    ) -> Result<Value, DetailedError> {
        match command {
            BridgeServerMessage::SubmitPrompt { text, .. } => {
                let turn_id = session.submit(text).await.map_err(|error| {
                    DetailedError::because(StatusCode::CONFLICT, PROMPT_NOT_ACCEPTED, error)
                })?;
                Ok(json!({"turn_id": turn_id}))
            }
            BridgeServerMessage::CancelTurn { turn_id, .. } => {
                let requested = session.cancel(turn_id).await.map_err(|error| {
                    DetailedError::because(StatusCode::INTERNAL_SERVER_ERROR, CANCEL_FAILED, error)
                })?;
                Ok(json!({"requested": requested}))
            }
            BridgeServerMessage::ResolvePermission {
                decision_id,
                decision,
                ..
            } => hosted_resolve_permission(&session, decision_id, decision).await,
            BridgeServerMessage::ResolveForm {
                decision_id,
                decision,
                ..
            } => hosted_resolve_form(&session, decision_id, decision).await,
            BridgeServerMessage::GetForm { decision_id, .. } => {
                hosted_get_form(&session, decision_id).await
            }
            BridgeServerMessage::SetModel { model_id, tier, .. } => {
                self.hosted_set_model(owner, id, &session, &model_id, tier.as_deref())
                    .await
            }
            BridgeServerMessage::SetThoughtLevel {
                thought_level,
                tier,
                ..
            } => {
                self.hosted_set_thought_level(owner, id, &session, &thought_level, tier.as_deref())
                    .await
            }
            BridgeServerMessage::SetMode { mode_id, .. } => {
                self.hosted_set_mode(owner, id, &session, &mode_id).await
            }
            BridgeServerMessage::SwitchHarness { .. } => Err(ApiError(
                StatusCode::NOT_IMPLEMENTED,
                HOSTED_WORK_HARNESS_SWITCHING_UNAVAILABLE,
            )
            .into()),
            _ => Err(ApiError(StatusCode::BAD_REQUEST, INVALID_COMMAND).into()),
        }
    }

    async fn hosted_set_model(
        &self,
        owner: &str,
        id: Uuid,
        session: &LiveSession,
        model_id: &str,
        tier: Option<&str>,
    ) -> Result<Value, DetailedError> {
        if tier.is_some_and(|value| value != "lead") {
            return Err(ApiError(StatusCode::NOT_IMPLEMENTED, SINGLE_TIER_MODEL_CONTROL).into());
        }
        session
            .set_model(model_id.to_owned())
            .await
            .map_err(|error| {
                DetailedError::because(StatusCode::CONFLICT, MODEL_CHANGE_REJECTED, error)
            })?;
        self.update_hosted_controls(owner, id, session.controls().await)
            .await?;
        Ok(json!({"model": model_id}))
    }

    async fn hosted_set_thought_level(
        &self,
        owner: &str,
        id: Uuid,
        session: &LiveSession,
        thought_level: &str,
        tier: Option<&str>,
    ) -> Result<Value, DetailedError> {
        if tier.is_some_and(|value| value != "lead") {
            return Err(ApiError(StatusCode::NOT_IMPLEMENTED, SINGLE_TIER_EFFORT_CONTROL).into());
        }
        session
            .set_thought_level(thought_level.to_owned())
            .await
            .map_err(|error| {
                DetailedError::because(StatusCode::CONFLICT, THOUGHT_LEVEL_CHANGE_REJECTED, error)
            })?;
        self.update_hosted_controls(owner, id, session.controls().await)
            .await?;
        Ok(json!({"thought_level": thought_level}))
    }

    async fn hosted_set_mode(
        &self,
        owner: &str,
        id: Uuid,
        session: &LiveSession,
        mode_id: &str,
    ) -> Result<Value, DetailedError> {
        session
            .set_mode(mode_id.to_owned())
            .await
            .map_err(|error| {
                DetailedError::because(StatusCode::CONFLICT, MODE_CHANGE_REJECTED, error)
            })?;
        let active_mode = session
            .active_mode()
            .await
            .unwrap_or_else(|| mode_id.to_owned());
        self.update_hosted_controls(owner, id, session.controls().await)
            .await?;
        Ok(json!({"mode_id": active_mode}))
    }
}

async fn hosted_resolve_permission(
    session: &LiveSession,
    decision_id: Uuid,
    decision: PermissionDecision,
) -> Result<Value, DetailedError> {
    let status = session
        .broker()
        .resolve(decision_id, decision)
        .await
        .map_err(|error| {
            DetailedError::because(StatusCode::INTERNAL_SERVER_ERROR, DECISION_FAILED, error)
        })?;
    Ok(json!({"status": status}))
}

async fn hosted_resolve_form(
    session: &LiveSession,
    decision_id: Uuid,
    decision: FormDecision,
) -> Result<Value, DetailedError> {
    let status = session
        .broker()
        .resolve_form(decision_id, decision)
        .await
        .map_err(|error| {
            DetailedError::because(StatusCode::INTERNAL_SERVER_ERROR, FORM_FAILED, error)
        })?;
    Ok(json!({"status": status}))
}

async fn hosted_get_form(session: &LiveSession, decision_id: Uuid) -> Result<Value, DetailedError> {
    match session.broker().form(decision_id).await {
        Some(form) => Ok(serde_json::to_value(form).map_err(|error| {
            DetailedError::because(
                StatusCode::INTERNAL_SERVER_ERROR,
                FORM_ENCODING_FAILED,
                error,
            )
        })?),
        None => Err(ApiError(StatusCode::NOT_FOUND, FORM_UNAVAILABLE).into()),
    }
}
