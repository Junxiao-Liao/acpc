use acpc_protocol::approvals::PermissionDecision;
use acpc_protocol::elicitation::FormDecision;
use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::extract::{json_body, path_value, query_value, replay_error};
use crate::mutation::commit;
use crate::sessions::live_session;
use crate::{ApiError, HostState};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PromptBody {
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PermissionBody {
    decision: PermissionDecision,
}

#[derive(Deserialize)]
pub struct EventsQuery {
    after_seq: Option<i64>,
}

pub(crate) async fn submit_prompt(
    State(state): State<HostState>,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<PromptBody>, JsonRejection>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let Path(id) = path_value(id)?;
    let Json(body) = json_body(body)?;
    commit(async move {
        let session = live_session(&state, id).await?;
        let turn_id = session
            .submit(body.text)
            .await
            .map_err(|_| ApiError(StatusCode::CONFLICT, "prompt not accepted"))?;
        Ok((StatusCode::ACCEPTED, Json(json!({"turn_id":turn_id}))))
    })
    .await
}

pub(crate) async fn cancel_turn(
    State(state): State<HostState>,
    ids: Result<Path<(Uuid, Uuid)>, PathRejection>,
) -> Result<Json<Value>, ApiError> {
    let Path((id, turn_id)) = path_value(ids)?;
    commit(async move {
        let session = live_session(&state, id).await?;
        let requested = session.cancel(turn_id).await.map_err(|_| {
            ApiError(
                StatusCode::INTERNAL_SERVER_ERROR,
                "cancellation recording failed",
            )
        })?;
        Ok(Json(json!({"requested":requested})))
    })
    .await
}

pub(crate) async fn decisions(
    State(state): State<HostState>,
    id: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<Value>, ApiError> {
    let Path(id) = path_value(id)?;
    let session = live_session(&state, id).await?;
    let cards = session.broker().cards().await;
    Ok(Json(json!(cards)))
}

pub(crate) async fn resolve_permission(
    State(state): State<HostState>,
    ids: Result<Path<(Uuid, Uuid)>, PathRejection>,
    body: Result<Json<PermissionBody>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let Path((id, decision_id)) = path_value(ids)?;
    let Json(body) = json_body(body)?;
    commit(async move {
        let session = live_session(&state, id).await?;
        let status = session
            .broker()
            .resolve(decision_id, body.decision)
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

pub(crate) async fn resolve_form(
    State(state): State<HostState>,
    ids: Result<Path<(Uuid, Uuid)>, PathRejection>,
    decision: Result<Json<FormDecision>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let Path((id, decision_id)) = path_value(ids)?;
    let Json(decision) = json_body(decision)?;
    commit(async move {
        let session = live_session(&state, id).await?;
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

pub(crate) async fn events(
    State(state): State<HostState>,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<EventsQuery>, QueryRejection>,
) -> Result<Json<Value>, ApiError> {
    let Path(id) = path_value(id)?;
    let Query(query) = query_value(query)?;
    let after_seq = query.after_seq.unwrap_or(0);
    if after_seq < 0 {
        return Err(ApiError(StatusCode::BAD_REQUEST, "invalid replay cursor"));
    }
    if !state
        .store
        .exists(id)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "event replay failed"))?
    {
        return Err(ApiError(StatusCode::NOT_FOUND, "unknown session"));
    }
    let events = state
        .store
        .replay(id, after_seq)
        .await
        .map_err(replay_error)?;
    Ok(Json(json!(events)))
}
