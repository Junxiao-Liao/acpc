use std::sync::Arc;
use std::time::Duration;

#[cfg(target_os = "linux")]
use acpc_core::LiveSession;
use acpc_protocol::remote_work::BridgeServerMessage;
use axum::http::StatusCode;
use serde_json::Value;
#[cfg(target_os = "linux")]
use serde_json::json;
use tokio::sync::oneshot;
use tokio::time::timeout;
use uuid::Uuid;

use super::store::{BridgedState, RemoteWorks, WorkBackend};
#[cfg(target_os = "linux")]
use super::strings::{
    CANCEL_FAILED, DECISION_FAILED, FORM_ENCODING_FAILED, FORM_FAILED,
    HOSTED_WORK_HARNESS_SWITCHING_UNAVAILABLE, INVALID_COMMAND, MODE_CHANGE_REJECTED,
    MODEL_CHANGE_REJECTED, SINGLE_TIER_EFFORT_CONTROL, SINGLE_TIER_MODEL_CONTROL,
    THOUGHT_LEVEL_CHANGE_REJECTED,
};
use super::strings::{
    INVALID_REMOTE_COMMAND, REMOTE_WORK_DISCONNECTED, REMOTE_WORK_NOT_FOUND, REMOTE_WORK_TIMED_OUT,
};
use crate::ApiError;
#[cfg(target_os = "linux")]
use crate::strings::{FORM_UNAVAILABLE, PROMPT_NOT_ACCEPTED};

const BRIDGE_RPC_TIMEOUT: Duration = Duration::from_secs(30);

impl RemoteWorks {
    pub(super) async fn dispatch(
        &self,
        owner: &str,
        id: Uuid,
        command: BridgeServerMessage,
    ) -> Result<Value, ApiError> {
        enum Target {
            Bridged(
                Arc<BridgedState>,
                Uuid,
                oneshot::Receiver<Result<Value, ApiError>>,
            ),
            #[cfg(target_os = "linux")]
            Hosted(LiveSession),
        }
        let target = {
            let works = self.inner.works.lock().await;
            let entry = works
                .get(&id)
                .filter(|entry| entry.owner == owner)
                .ok_or(ApiError(StatusCode::NOT_FOUND, REMOTE_WORK_NOT_FOUND))?;
            match &entry.backend {
                WorkBackend::Bridged(state) => {
                    let Some(request_id) = bridge_command_request_id(&command) else {
                        return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_REMOTE_COMMAND));
                    };
                    let (tx, rx) = oneshot::channel();
                    state.pending.lock().await.insert(request_id, tx);
                    Target::Bridged(Arc::clone(state), request_id, rx)
                }
                #[cfg(target_os = "linux")]
                WorkBackend::Hosted { session, .. } => Target::Hosted(session.clone()),
            }
        };
        match target {
            Target::Bridged(state, request_id, rx) => {
                if state.outbound.send(command).await.is_err() {
                    state.pending.lock().await.remove(&request_id);
                    return Err(ApiError(StatusCode::GONE, REMOTE_WORK_DISCONNECTED));
                }
                match timeout(BRIDGE_RPC_TIMEOUT, rx).await {
                    Ok(Ok(result)) => result,
                    Ok(Err(_)) => Err(ApiError(StatusCode::GONE, REMOTE_WORK_DISCONNECTED)),
                    Err(_) => {
                        state.pending.lock().await.remove(&request_id);
                        Err(ApiError(StatusCode::GATEWAY_TIMEOUT, REMOTE_WORK_TIMED_OUT))
                    }
                }
            }
            #[cfg(target_os = "linux")]
            Target::Hosted(session) => match command {
                BridgeServerMessage::SubmitPrompt { text, .. } => {
                    let turn_id = session
                        .submit(text)
                        .await
                        .map_err(|_| ApiError(StatusCode::CONFLICT, PROMPT_NOT_ACCEPTED))?;
                    Ok(json!({"turn_id": turn_id}))
                }
                BridgeServerMessage::CancelTurn { turn_id, .. } => {
                    let requested = session
                        .cancel(turn_id)
                        .await
                        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, CANCEL_FAILED))?;
                    Ok(json!({"requested": requested}))
                }
                BridgeServerMessage::ResolvePermission {
                    decision_id,
                    decision,
                    ..
                } => {
                    let status = session
                        .broker()
                        .resolve(decision_id, decision)
                        .await
                        .map_err(|_| {
                            ApiError(StatusCode::INTERNAL_SERVER_ERROR, DECISION_FAILED)
                        })?;
                    Ok(json!({"status": status}))
                }
                BridgeServerMessage::ResolveForm {
                    decision_id,
                    decision,
                    ..
                } => {
                    let status = session
                        .broker()
                        .resolve_form(decision_id, decision)
                        .await
                        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, FORM_FAILED))?;
                    Ok(json!({"status": status}))
                }
                BridgeServerMessage::GetForm { decision_id, .. } => {
                    match session.broker().form(decision_id).await {
                        Some(form) => Ok(serde_json::to_value(form).map_err(|_| {
                            ApiError(StatusCode::INTERNAL_SERVER_ERROR, FORM_ENCODING_FAILED)
                        })?),
                        None => Err(ApiError(StatusCode::NOT_FOUND, FORM_UNAVAILABLE)),
                    }
                }
                BridgeServerMessage::SetModel { model_id, tier, .. } => {
                    if tier.as_deref().is_some_and(|value| value != "lead") {
                        return Err(ApiError(
                            StatusCode::NOT_IMPLEMENTED,
                            SINGLE_TIER_MODEL_CONTROL,
                        ));
                    }
                    session
                        .set_model(model_id.clone())
                        .await
                        .map_err(|_| ApiError(StatusCode::CONFLICT, MODEL_CHANGE_REJECTED))?;
                    self.update_hosted_controls(owner, id, session.controls().await)
                        .await?;
                    Ok(json!({"model": model_id}))
                }
                BridgeServerMessage::SetThoughtLevel {
                    thought_level,
                    tier,
                    ..
                } => {
                    if tier.as_deref().is_some_and(|value| value != "lead") {
                        return Err(ApiError(
                            StatusCode::NOT_IMPLEMENTED,
                            SINGLE_TIER_EFFORT_CONTROL,
                        ));
                    }
                    session
                        .set_thought_level(thought_level.clone())
                        .await
                        .map_err(|_| {
                            ApiError(StatusCode::CONFLICT, THOUGHT_LEVEL_CHANGE_REJECTED)
                        })?;
                    self.update_hosted_controls(owner, id, session.controls().await)
                        .await?;
                    Ok(json!({"thought_level": thought_level}))
                }
                BridgeServerMessage::SetMode { mode_id, .. } => {
                    session
                        .set_mode(mode_id.clone())
                        .await
                        .map_err(|_| ApiError(StatusCode::CONFLICT, MODE_CHANGE_REJECTED))?;
                    let active_mode = session.active_mode().await.unwrap_or(mode_id.clone());
                    self.update_hosted_controls(owner, id, session.controls().await)
                        .await?;
                    Ok(json!({"mode_id": active_mode}))
                }
                BridgeServerMessage::SwitchHarness { .. } => Err(ApiError(
                    StatusCode::NOT_IMPLEMENTED,
                    HOSTED_WORK_HARNESS_SWITCHING_UNAVAILABLE,
                )),
                _ => Err(ApiError(StatusCode::BAD_REQUEST, INVALID_COMMAND)),
            },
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
