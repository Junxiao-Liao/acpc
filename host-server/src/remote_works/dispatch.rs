use std::sync::Arc;
use std::time::Duration;

#[cfg(target_os = "linux")]
use acpc_core::LiveSession;
#[cfg(target_os = "linux")]
use acpc_protocol::approvals::PermissionDecision;
#[cfg(target_os = "linux")]
use acpc_protocol::elicitation::FormDecision;
use acpc_protocol::remote_work::{
    BridgeServerMessage, DEEP_RESEARCH_CAPABILITY, RemoteWorkOrigin, RemoteWorkSummary,
};
use axum::http::StatusCode;
use serde_json::Value;
#[cfg(target_os = "linux")]
use serde_json::json;
use tokio::sync::oneshot;
use tokio::time::timeout;
use uuid::Uuid;

use super::store::{BridgedState, RemoteWorks, WorkBackend, WorkEntry};
#[cfg(target_os = "linux")]
use super::strings::{
    CANCEL_FAILED, DECISION_FAILED, FORM_ENCODING_FAILED, FORM_FAILED,
    HOSTED_WORK_HARNESS_SWITCHING_UNAVAILABLE, INVALID_COMMAND, MODE_CHANGE_REJECTED,
    MODEL_CHANGE_REJECTED, SINGLE_TIER_EFFORT_CONTROL, SINGLE_TIER_MODEL_CONTROL,
    THOUGHT_LEVEL_CHANGE_REJECTED,
};
use super::strings::{
    INVALID_REMOTE_COMMAND, REMOTE_PEER_NO_RESEARCH, REMOTE_WORK_DISCONNECTED,
    REMOTE_WORK_NOT_FOUND, REMOTE_WORK_TIMED_OUT,
};
use crate::strings::RESEARCH_NEEDS_WEB_ACCESS;
#[cfg(target_os = "linux")]
use crate::strings::{FORM_UNAVAILABLE, PROMPT_NOT_ACCEPTED};
use crate::{ApiError, DetailedError};

const BRIDGE_RPC_TIMEOUT: Duration = Duration::from_secs(30);

enum Target {
    Bridged(
        Arc<BridgedState>,
        Uuid,
        oneshot::Receiver<Result<Value, DetailedError>>,
    ),
    #[cfg(target_os = "linux")]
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
            if asks_for_research(&command) {
                require_research(&entry.summary)?;
            }
            resolve_target(entry, &command).await?
        };
        self.dispatch_target(owner, id, target, command).await
    }

    #[cfg(target_os = "linux")]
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
            Target::Hosted(session) => self.hosted_dispatch(owner, id, session, command).await,
        }
    }

    #[cfg(not(target_os = "linux"))]
    async fn dispatch_target(
        &self,
        _: &str,
        _: Uuid,
        target: Target,
        command: BridgeServerMessage,
    ) -> Result<Value, DetailedError> {
        let Target::Bridged(state, request_id, rx) = target;
        bridge_rpc(state, request_id, rx, command).await
    }
}

fn asks_for_research(command: &BridgeServerMessage) -> bool {
    matches!(
        command,
        BridgeServerMessage::SubmitPrompt {
            research: Some(_),
            ..
        }
    )
}

fn require_research(work: &RemoteWorkSummary) -> Result<(), ApiError> {
    let refusal = match work.origin {
        RemoteWorkOrigin::Hosted => RESEARCH_NEEDS_WEB_ACCESS,
        RemoteWorkOrigin::Local if work.offers(DEEP_RESEARCH_CAPABILITY) => return Ok(()),
        RemoteWorkOrigin::Local => REMOTE_PEER_NO_RESEARCH,
    };
    Err(ApiError(StatusCode::CONFLICT, refusal))
}

#[cfg(target_os = "linux")]
fn resolve_target_sync(entry: &WorkEntry) -> Option<LiveSession> {
    match &entry.backend {
        WorkBackend::Hosted { session, .. } => Some(session.clone()),
        WorkBackend::Bridged(_) => None,
    }
}

#[cfg(target_os = "linux")]
async fn resolve_target(
    entry: &WorkEntry,
    command: &BridgeServerMessage,
) -> Result<Target, ApiError> {
    if let Some(session) = resolve_target_sync(entry) {
        return Ok(Target::Hosted(session));
    }
    let WorkBackend::Bridged(state) = &entry.backend else {
        return Err(ApiError(StatusCode::NOT_FOUND, REMOTE_WORK_NOT_FOUND));
    };
    bridged_target(state, command).await
}

#[cfg(not(target_os = "linux"))]
async fn resolve_target(
    entry: &WorkEntry,
    command: &BridgeServerMessage,
) -> Result<Target, ApiError> {
    let WorkBackend::Bridged(state) = &entry.backend;
    bridged_target(state, command).await
}

async fn bridged_target(
    state: &Arc<BridgedState>,
    command: &BridgeServerMessage,
) -> Result<Target, ApiError> {
    let Some(request_id) = bridge_command_request_id(command) else {
        return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_REMOTE_COMMAND));
    };
    let (tx, rx) = oneshot::channel();
    state.pending.lock().await.insert(request_id, tx);
    Ok(Target::Bridged(Arc::clone(state), request_id, rx))
}

async fn bridge_rpc(
    state: Arc<BridgedState>,
    request_id: Uuid,
    rx: oneshot::Receiver<Result<Value, DetailedError>>,
    command: BridgeServerMessage,
) -> Result<Value, DetailedError> {
    if state.outbound.send(command).await.is_err() {
        state.pending.lock().await.remove(&request_id);
        return Err(ApiError(StatusCode::GONE, REMOTE_WORK_DISCONNECTED).into());
    }
    match timeout(BRIDGE_RPC_TIMEOUT, rx).await {
        Ok(Ok(result)) => result,
        Ok(Err(_)) => Err(ApiError(StatusCode::GONE, REMOTE_WORK_DISCONNECTED).into()),
        Err(_) => {
            state.pending.lock().await.remove(&request_id);
            Err(ApiError(StatusCode::GATEWAY_TIMEOUT, REMOTE_WORK_TIMED_OUT).into())
        }
    }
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
        | BridgeServerMessage::SearchFiles { request_id, .. } => Some(*request_id),
        BridgeServerMessage::Registered { .. } | BridgeServerMessage::Close => None,
    }
}

#[cfg(target_os = "linux")]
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
        let active_mode = session.active_mode().await.unwrap_or(mode_id.to_owned());
        self.update_hosted_controls(owner, id, session.controls().await)
            .await?;
        Ok(json!({"mode_id": active_mode}))
    }
}

#[cfg(target_os = "linux")]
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

#[cfg(target_os = "linux")]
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

#[cfg(target_os = "linux")]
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
