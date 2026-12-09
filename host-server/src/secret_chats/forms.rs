use acpc_core::approvals::FormView;
use acpc_protocol::elicitation::FormDecision;
use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::ApiError;
use crate::extract::{json_body, path_value};
use crate::hosted_auth::{self, HostedAuth};
use crate::mutation::commit;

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
        .ok_or(ApiError(StatusCode::NOT_FOUND, "secret chats unavailable"))?;
    let (session, _) = chats.find(id, &owner).await?;
    session
        .broker()
        .form(decision_id)
        .await
        .map(Json)
        .ok_or(ApiError(StatusCode::NOT_FOUND, "form unavailable"))
}

pub(super) async fn resolve(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    ids: Result<Path<(Uuid, Uuid)>, PathRejection>,
    body: Result<Json<FormDecision>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let (id, decision_id) = path_value(ids)?;
    let decision = json_body(body)?;
    let chats = auth
        .secret_chats
        .clone()
        .ok_or(ApiError(StatusCode::NOT_FOUND, "secret chats unavailable"))?;
    commit(async move {
        let (session, _) = chats.find(id, &owner).await?;
        let status = session
            .broker()
            .resolve_form(decision_id, decision)
            .await
            .map_err(|_| {
                ApiError(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "decision recording failed",
                )
            })?;
        Ok(Json(json!({"status":status})))
    })
    .await
}
