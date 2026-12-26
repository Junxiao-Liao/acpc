use acpc_core::approvals::FormView;
use acpc_protocol::elicitation::FormDecision;
use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use super::strings::SECRET_CHATS_UNAVAILABLE;
use crate::extract::{json_body, path_value};
use crate::hosted_auth::{self, HostedAuth};
use crate::mutation::commit;
use crate::strings::{DECISION_RECORDING_FAILED, FORM_UNAVAILABLE};
use crate::{ApiError, DetailedError};

pub(super) async fn get(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    ids: Result<Path<(Uuid, Uuid)>, PathRejection>,
) -> Result<Json<FormView>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let (id, decision_id) = path_value(ids)?;
    let chats = auth
        .secret_chats
        .as_ref()
        .ok_or(ApiError(StatusCode::NOT_FOUND, SECRET_CHATS_UNAVAILABLE))?;
    let (session, _) = chats.find(id, &owner).await?;
    session
        .broker()
        .form(decision_id)
        .await
        .map(Json)
        .ok_or(ApiError(StatusCode::NOT_FOUND, FORM_UNAVAILABLE))
}

pub(super) async fn resolve(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    ids: Result<Path<(Uuid, Uuid)>, PathRejection>,
    body: Result<Json<FormDecision>, JsonRejection>,
) -> Result<Json<Value>, DetailedError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let (id, decision_id) = path_value(ids)?;
    let decision = json_body(body)?;
    let chats = auth
        .secret_chats
        .clone()
        .ok_or(ApiError(StatusCode::NOT_FOUND, SECRET_CHATS_UNAVAILABLE))?;
    commit(async move {
        let (session, _) = chats.find(id, &owner).await?;
        let status = session
            .broker()
            .resolve_form(decision_id, decision)
            .await
            .map_err(|error| {
                DetailedError::because(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    DECISION_RECORDING_FAILED,
                    error,
                )
            })?;
        Ok(Json(json!({"status":status})))
    })
    .await
}
