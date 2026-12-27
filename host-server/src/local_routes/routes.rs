use acpc_core::approvals::BrokerCard;
use acpc_protocol::approvals::PermissionDecision;
use acpc_protocol::elicitation::FormDecision;
use acpc_protocol::orchestration::ResearchRequest;
use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::event_cursor::EventsQuery;
use crate::extract::{json_body, path_value, query_value, replay_error};
use crate::local_routes::sessions::live_session;
use crate::mutation::commit;
use crate::strings::{
    CANCELLATION_RECORDING_FAILED, DECISION_RECORDING_FAILED, EVENT_REPLAY_FAILED,
    FORM_UNAVAILABLE, HISTORY_LOAD_FAILED, INVALID_HISTORY_CURSOR, INVALID_REPLAY_CURSOR,
    PROMPT_NOT_ACCEPTED, UNKNOWN_SESSION,
};
use crate::{ApiError, DetailedError, HostState};

pub(crate) async fn attention(State(state): State<HostState>) -> Json<Value> {
    let sessions = state.sessions.lock().await.clone();
    let mut items = Vec::new();
    for (id, session) in &sessions {
        for card in session.broker().cards().await {
            let mut item = match card {
                BrokerCard::Permission(card) => json!({
                    "decision_id": card.decision_id,
                    "type": "permission",
                    "origin": card.origin,
                }),
                BrokerCard::Form(view) => json!({
                    "decision_id": view.card.decision_id,
                    "type": "form",
                }),
            };
            if let Some(map) = item.as_object_mut() {
                map.insert("kind".to_owned(), json!("local"));
                map.insert("id".to_owned(), json!(id));
            }
            items.push(item);
        }
    }
    Json(json!(items))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PromptBody {
    pub(crate) text: String,
    #[serde(default)]
    pub(crate) research: Option<ResearchRequest>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PermissionBody {
    pub(crate) decision: PermissionDecision,
}

pub(crate) async fn submit_prompt(
    State(state): State<HostState>,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<PromptBody>, JsonRejection>,
) -> Result<(StatusCode, Json<Value>), DetailedError> {
    let id = path_value(id)?;
    let body = json_body(body)?;
    commit(async move {
        let session = live_session(&state, id).await?;
        let turn_id = session
            .submit_prompt(body.text, body.research)
            .await
            .map_err(|error| {
                DetailedError::because(StatusCode::CONFLICT, PROMPT_NOT_ACCEPTED, error)
            })?;
        Ok((StatusCode::ACCEPTED, Json(json!({"turn_id":turn_id}))))
    })
    .await
}

pub(crate) async fn cancel_turn(
    State(state): State<HostState>,
    ids: Result<Path<(Uuid, Uuid)>, PathRejection>,
) -> Result<Json<Value>, DetailedError> {
    let (id, turn_id) = path_value(ids)?;
    commit(async move {
        let session = live_session(&state, id).await?;
        let requested = session.cancel(turn_id).await.map_err(|error| {
            DetailedError::because(
                StatusCode::INTERNAL_SERVER_ERROR,
                CANCELLATION_RECORDING_FAILED,
                error,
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
    let id = path_value(id)?;
    let session = live_session(&state, id).await?;
    let cards = session.broker().cards().await;
    Ok(Json(json!(cards)))
}

pub(crate) async fn resolve_permission(
    State(state): State<HostState>,
    ids: Result<Path<(Uuid, Uuid)>, PathRejection>,
    body: Result<Json<PermissionBody>, JsonRejection>,
) -> Result<Json<Value>, DetailedError> {
    let (id, decision_id) = path_value(ids)?;
    let body = json_body(body)?;
    commit(async move {
        let session = live_session(&state, id).await?;
        let status = session
            .broker()
            .resolve(decision_id, body.decision)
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

pub(crate) async fn get_form(
    State(state): State<HostState>,
    ids: Result<Path<(Uuid, Uuid)>, PathRejection>,
) -> Result<Json<Value>, ApiError> {
    let (id, decision_id) = path_value(ids)?;
    let session = live_session(&state, id).await?;
    let form = session
        .broker()
        .form(decision_id)
        .await
        .ok_or(ApiError(StatusCode::NOT_FOUND, FORM_UNAVAILABLE))?;
    Ok(Json(json!(form)))
}

pub(crate) async fn resolve_form(
    State(state): State<HostState>,
    ids: Result<Path<(Uuid, Uuid)>, PathRejection>,
    decision: Result<Json<FormDecision>, JsonRejection>,
) -> Result<Json<Value>, DetailedError> {
    let (id, decision_id) = path_value(ids)?;
    let decision = json_body(decision)?;
    commit(async move {
        let session = live_session(&state, id).await?;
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HistoryQuery {
    pub before: Option<i64>,
}

pub(crate) async fn history(
    State(state): State<HostState>,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<HistoryQuery>, QueryRejection>,
) -> Result<Json<Value>, ApiError> {
    let id = path_value(id)?;
    let query = query_value(query)?;
    if query.before.is_some_and(|before| before < 1) {
        return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_HISTORY_CURSOR));
    }
    if !state
        .store
        .exists(id)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, HISTORY_LOAD_FAILED))?
    {
        return Err(ApiError(StatusCode::NOT_FOUND, UNKNOWN_SESSION));
    }
    let page = state
        .store
        .history_page(id, query.before)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, HISTORY_LOAD_FAILED))?;
    Ok(Json(json!(page)))
}

pub(crate) async fn events(
    State(state): State<HostState>,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<EventsQuery>, QueryRejection>,
) -> Result<Json<Value>, ApiError> {
    let id = path_value(id)?;
    let query = query_value(query)?;
    let after_seq = query.after_seq.unwrap_or(0);
    if after_seq < 0 {
        return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_REPLAY_CURSOR));
    }
    if !state
        .store
        .exists(id)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, EVENT_REPLAY_FAILED))?
    {
        return Err(ApiError(StatusCode::NOT_FOUND, UNKNOWN_SESSION));
    }
    let events = state
        .store
        .replay(id, after_seq)
        .await
        .map_err(replay_error)?;
    Ok(Json(json!(events)))
}
