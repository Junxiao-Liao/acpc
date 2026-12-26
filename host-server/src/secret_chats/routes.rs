use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::ws::WebSocketUpgrade;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::{Json, Router};
use serde_json::{Value, json};
use uuid::Uuid;

use super::forms;
use super::strings::SECRET_CHATS_UNAVAILABLE;
use crate::event_cursor::{EventsQuery, parse_cursor};
use crate::extract::{json_body, path_value, query_value, replay_error};
use crate::hosted_auth::{self, HostedAuth};
use crate::local_routes::routes::{PermissionBody, PromptBody};
use crate::mutation::commit;
use crate::strings::{
    CANCELLATION_RECORDING_FAILED, DECISION_RECORDING_FAILED, ENCODING_FAILED, INVALID_MODE_ID,
    INVALID_MODEL_ID, INVALID_REPLAY_CURSOR, INVALID_THOUGHT_LEVEL, MODE_UPDATE_REJECTED,
    MODEL_UPDATE_REJECTED, PROMPT_NOT_ACCEPTED, RESEARCH_NEEDS_WEB_ACCESS,
    THOUGHT_LEVEL_UPDATE_REJECTED,
};
use crate::{ApiError, DetailedError, secret_chats::SecretChats};
use crate::{hosted_stream, hosted_stream::StreamAccess};

pub(crate) fn router() -> Router<HostedAuth> {
    Router::new()
        .route("/api/secret-chats", axum::routing::post(create_chat))
        .route("/api/secret-chats/{id}", axum::routing::delete(close_chat))
        .route(
            "/api/secret-chats/{id}/status",
            axum::routing::get(chat_status),
        )
        .route(
            "/api/secret-chats/{id}/prompts",
            axum::routing::post(submit_prompt),
        )
        .route(
            "/api/secret-chats/{id}/controls",
            axum::routing::get(chat_controls),
        )
        .route(
            "/api/secret-chats/{id}/models",
            axum::routing::get(search_models),
        )
        .route(
            "/api/secret-chats/{id}/model",
            axum::routing::post(set_model),
        )
        .route(
            "/api/secret-chats/{id}/effort",
            axum::routing::post(set_effort),
        )
        .route("/api/secret-chats/{id}/mode", axum::routing::post(set_mode))
        .route(
            "/api/secret-chats/{id}/permissions/{decision_id}",
            axum::routing::post(resolve_permission),
        )
        .route(
            "/api/secret-chats/{id}/turns/{turn_id}/cancel",
            axum::routing::post(cancel_turn),
        )
        .route(
            "/api/secret-chats/{id}/forms/{decision_id}",
            axum::routing::get(forms::get)
                .post(forms::resolve)
                .layer(axum::extract::DefaultBodyLimit::max(16 * 1024 + 256)),
        )
        .route("/api/secret-chats/{id}/events", axum::routing::get(events))
        .route(
            "/api/secret-chats/{id}/stream",
            axum::routing::get(stream_events),
        )
        .route(
            "/api/secret-chats/{id}/ws",
            axum::routing::get(stream_websocket),
        )
}

fn chats(auth: &HostedAuth) -> Result<SecretChats, ApiError> {
    auth.secret_chats
        .clone()
        .ok_or(ApiError(StatusCode::NOT_FOUND, SECRET_CHATS_UNAVAILABLE))
}

async fn create_chat(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
) -> Result<(StatusCode, Json<Value>), DetailedError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let chats = chats(&auth)?;
    commit(async move {
        let id = chats.create(owner.clone()).await?;
        let expires_at_ms = chats.expires_at(id, &owner).await?;
        Ok((
            StatusCode::CREATED,
            Json(json!({"id":id,"expires_at_ms":expires_at_ms})),
        ))
    })
    .await
}

async fn chat_status(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<Value>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let chats = chats(&auth)?;
    let expires_at_ms = chats.expires_at(id, &owner).await?;
    Ok(Json(json!({"id":id,"expires_at_ms":expires_at_ms})))
}

async fn close_chat(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
) -> Result<StatusCode, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let chats = chats(&auth)?;
    commit(async move {
        chats.close(id, &owner).await?;
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}

async fn submit_prompt(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<PromptBody>, JsonRejection>,
) -> Result<(StatusCode, Json<Value>), DetailedError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let body = json_body(body)?;
    if body.research.is_some() {
        return Err(ApiError(StatusCode::CONFLICT, RESEARCH_NEEDS_WEB_ACCESS).into());
    }
    let chats = chats(&auth)?;
    commit(async move {
        let (session, _) = chats.find(id, &owner).await?;
        let turn = session.submit(body.text).await.map_err(|error| {
            DetailedError::because(StatusCode::CONFLICT, PROMPT_NOT_ACCEPTED, error)
        })?;
        Ok((StatusCode::ACCEPTED, Json(json!({"turn_id":turn}))))
    })
    .await
}

async fn chat_controls(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<Value>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let chats = chats(&auth)?;
    let (session, _) = chats.find(id, &owner).await?;
    let controls = session.controls().await;
    let (choices, native) = controls.effective_mode_choices();
    let mut encoded = serde_json::to_value(&controls)
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, ENCODING_FAILED))?;
    if let Some(map) = encoded.as_object_mut() {
        map.insert(
            "mode_choices".to_owned(),
            serde_json::to_value(&choices)
                .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, ENCODING_FAILED))?,
        );
        map.insert("mode_choices_native".to_owned(), json!(native));
    }
    Ok(Json(encoded))
}

async fn search_models(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<crate::local_routes::login_routes::ModelSearchQuery>, QueryRejection>,
) -> Result<Json<Value>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let q = query_value(query)?.q.unwrap_or_default();
    let chats = chats(&auth)?;
    let (session, _) = chats.find(id, &owner).await?;
    let controls = session.controls().await;
    let result = controls.search_models(&q);
    Ok(Json(serde_json::to_value(result).map_err(|_| {
        ApiError(StatusCode::INTERNAL_SERVER_ERROR, ENCODING_FAILED)
    })?))
}

async fn set_model(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<crate::local_routes::login_routes::SetModelBody>, JsonRejection>,
) -> Result<Json<Value>, DetailedError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let body = json_body(body)?;
    if body.model_id.trim().is_empty() {
        return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_MODEL_ID).into());
    }
    let chats = chats(&auth)?;
    commit(async move {
        let (session, _) = chats.find(id, &owner).await?;
        session
            .set_model(body.model_id.clone())
            .await
            .map_err(|error| {
                DetailedError::because(StatusCode::CONFLICT, MODEL_UPDATE_REJECTED, error)
            })?;
        Ok(Json(json!({"model_id": body.model_id})))
    })
    .await
}

async fn set_effort(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<crate::local_routes::login_routes::SetEffortBody>, JsonRejection>,
) -> Result<Json<Value>, DetailedError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let body = json_body(body)?;
    let thought_level = body.thought_level.trim().to_owned();
    if thought_level.is_empty() {
        return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_THOUGHT_LEVEL).into());
    }
    let chats = chats(&auth)?;
    commit(async move {
        let (session, _) = chats.find(id, &owner).await?;
        session
            .set_thought_level(thought_level.clone())
            .await
            .map_err(|error| {
                DetailedError::because(StatusCode::CONFLICT, THOUGHT_LEVEL_UPDATE_REJECTED, error)
            })?;
        Ok(Json(json!({"thought_level": thought_level})))
    })
    .await
}

async fn set_mode(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<crate::local_routes::login_routes::SetModeBody>, JsonRejection>,
) -> Result<Json<Value>, DetailedError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let body = json_body(body)?;
    if body.mode_id.trim().is_empty() {
        return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_MODE_ID).into());
    }
    let chats = chats(&auth)?;
    commit(async move {
        let (session, _) = chats.find(id, &owner).await?;
        session
            .set_mode(body.mode_id.clone())
            .await
            .map_err(|error| {
                DetailedError::because(StatusCode::CONFLICT, MODE_UPDATE_REJECTED, error)
            })?;
        let active_mode = session.active_mode().await.unwrap_or(body.mode_id);
        Ok(Json(json!({"mode_id": active_mode})))
    })
    .await
}

async fn cancel_turn(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    ids: Result<Path<(Uuid, Uuid)>, PathRejection>,
) -> Result<Json<Value>, DetailedError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let (id, turn_id) = path_value(ids)?;
    let chats = chats(&auth)?;
    commit(async move {
        let (session, _) = chats.find(id, &owner).await?;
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

async fn resolve_permission(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    ids: Result<Path<(Uuid, Uuid)>, PathRejection>,
    body: Result<Json<PermissionBody>, JsonRejection>,
) -> Result<Json<Value>, DetailedError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let (id, decision_id) = path_value(ids)?;
    let body = json_body(body)?;
    let chats = chats(&auth)?;
    commit(async move {
        let (session, _) = chats.find(id, &owner).await?;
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

async fn stream_events(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<EventsQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    let feed = chat_feed(auth, headers, id, query).await?;
    Ok(hosted_stream::sse(feed))
}

async fn stream_websocket(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<EventsQuery>, QueryRejection>,
    upgrade: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let feed = chat_feed(auth, headers, id, query).await?;
    Ok(hosted_stream::websocket(upgrade, feed))
}

async fn chat_feed(
    auth: HostedAuth,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<EventsQuery>, QueryRejection>,
) -> Result<hosted_stream::HostedFeed, ApiError> {
    let access = StreamAccess::open(auth.clone(), &headers).await?;
    let id = path_value(id)?;
    let seq = parse_cursor(query_value(query)?.after_seq, &headers)?;
    let owner = access.owner().to_owned();
    let (store, closed) = chats(&auth)?.stream_store(id, &owner).await?;
    let subscription = store.subscribe(id, seq).await.map_err(replay_error)?;
    Ok(hosted_stream::subscription_feed(
        access,
        subscription,
        Some(closed),
    ))
}

async fn events(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<EventsQuery>, QueryRejection>,
) -> Result<Json<Value>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let query = query_value(query)?;
    let after_seq = query.after_seq.unwrap_or(0);
    if after_seq < 0 {
        return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_REPLAY_CURSOR));
    }
    let (_, store) = chats(&auth)?.find(id, &owner).await?;
    let events = store.replay(id, after_seq).await.map_err(replay_error)?;
    Ok(Json(json!(events)))
}
