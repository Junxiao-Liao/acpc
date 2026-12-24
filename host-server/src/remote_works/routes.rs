pub(super) mod control;

use acpc_protocol::approvals::PermissionDecision;
use acpc_protocol::elicitation::FormDecision;
use acpc_protocol::remote_work::{BridgeClientMessage, BridgeServerMessage};
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Json, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::{Router, routing};
use futures_util::{SinkExt, StreamExt};
#[cfg(target_os = "linux")]
use rust_i18n::t;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use uuid::Uuid;

use super::history::BridgeEventRejection;
use super::store::BridgedRegistration;
#[cfg(target_os = "linux")]
#[cfg(target_os = "linux")]
use super::strings::FALLBACK_HOSTED_WORK_TITLE;
use super::strings::{
    HOSTED_WORKS_RUNTIME_UNAVAILABLE, PROMPT_MUST_NOT_BE_EMPTY, REMOTE_PEER_NO_FILE_SEARCH,
};
use crate::ApiError;
use crate::event_cursor::{EventsQuery, parse_cursor};
use crate::extract::{json_body, path_value, query_value};
use crate::files::invalid_file_query;
use crate::hosted_auth::{self, HostedAuth};
use crate::hosted_stream::{self, StreamAccess};
#[cfg(target_os = "linux")]
use crate::mutation::commit;
use crate::strings::{ENCODING_FAILED, INVALID_REPLAY_CURSOR};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateWorkBody {
    title: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PromptBody {
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PermissionBody {
    decision: PermissionDecision,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SwitchBody {
    harness: String,
}

#[derive(Deserialize)]
struct ModelQuery {
    q: Option<String>,
}

#[derive(Deserialize)]
struct RemoteFilesQuery {
    q: Option<String>,
    limit: Option<usize>,
}

pub(crate) fn router() -> Router<HostedAuth> {
    Router::new()
        .route("/ws", routing::get(connect_bridge))
        .route("/api/remote-works/connect", routing::get(connect_bridge))
        .route(
            "/api/works",
            routing::get(list_works).post(create_hosted_work),
        )
        .route("/api/works/{id}", routing::delete(close_work))
        .route("/api/works/{id}/events", routing::get(work_events))
        .route("/api/works/{id}/snapshot", routing::get(work_snapshot))
        .route("/api/works/{id}/stream", routing::get(work_stream))
        .route("/api/works/{id}/ws", routing::get(work_websocket))
        .route("/api/works/{id}/prompts", routing::post(submit_prompt))
        .route(
            "/api/works/{id}/turns/{turn_id}/cancel",
            routing::post(cancel_turn),
        )
        .route(
            "/api/works/{id}/permissions/{decision_id}",
            routing::post(resolve_permission),
        )
        .route(
            "/api/works/{id}/forms/{decision_id}",
            routing::get(get_form).post(resolve_form),
        )
        .route("/api/works/{id}/switch", routing::post(switch_harness))
        .route("/api/works/{id}/model", routing::post(control::set_model))
        .route("/api/works/{id}/effort", routing::post(control::set_effort))
        .route("/api/works/{id}/mode", routing::post(control::set_mode))
        .route("/api/works/{id}/models", routing::get(search_models))
        .route("/api/works/{id}/files", routing::get(search_files))
}

async fn connect_bridge(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    Ok(upgrade
        .max_message_size(512 * 1024)
        .max_frame_size(512 * 1024)
        .on_upgrade(move |socket| run_bridge_socket(auth, owner, socket)))
}

async fn run_bridge_socket(auth: HostedAuth, owner: String, socket: WebSocket) {
    let (mut sink, mut stream) = socket.split();
    let Some(Ok(Message::Text(first))) = stream.next().await else {
        return;
    };
    let Ok(BridgeClientMessage::Register {
        id,
        title,
        harness,
        cwd,
        controls,
        capabilities,
    }) = serde_json::from_str::<BridgeClientMessage>(&first)
    else {
        return;
    };
    let (out_tx, mut out_rx) = mpsc::channel::<BridgeServerMessage>(32);
    let Ok(state) = auth
        .remote_works
        .register_bridged(BridgedRegistration {
            owner: owner.clone(),
            id,
            title,
            harness,
            cwd,
            controls,
            capabilities,
            outbound: out_tx,
        })
        .await
    else {
        return;
    };
    let mut client_closed = false;
    loop {
        tokio::select! {
            Some(outbound) = out_rx.recv() => {
                let is_close = matches!(outbound, BridgeServerMessage::Close);
                if let Ok(encoded) = serde_json::to_string(&outbound)
                    && sink.send(Message::Text(encoded.into())).await.is_err()
                {
                    break;
                }
                if is_close {
                    break;
                }
            }
            incoming = stream.next() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        match serde_json::from_str::<BridgeClientMessage>(&text) {
                            Ok(BridgeClientMessage::Event { event }) => {
                                match auth.remote_works
                                    .push_bridged_event(&owner, id, &state, event, auth.web_push.as_ref())
                                    .await
                                {
                                    Ok(()) | Err(BridgeEventRejection::Duplicate) => {}
                                    Err(_) => break,
                                }
                            }
                            Ok(BridgeClientMessage::Controls { controls }) => {
                                if auth.remote_works
                                    .update_bridged_controls(&owner, id, &state, controls)
                                    .await
                                    .is_err()
                                {
                                    break;
                                }
                            }
                            Ok(BridgeClientMessage::Response { request_id, ok, payload }) => {
                                auth.remote_works
                                    .complete_bridged_response(&owner, id, request_id, ok, payload)
                                    .await;
                            }
                            Ok(BridgeClientMessage::Heartbeat) => {}
                            _ => {}
                        }
                    }
                    Some(Ok(Message::Ping(data))) => {
                        if sink.send(Message::Pong(data)).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Close(_))) => {
                        client_closed = true;
                        break;
                    }
                    Some(Err(_)) | None => break,
                    _ => {}
                }
            }
        }
    }
    if client_closed {
        auth.remote_works
            .unregister_bridged(&owner, id, &state)
            .await;
    } else {
        auth.remote_works
            .disconnect_bridged(&owner, id, &state)
            .await;
    }
}

fn encode_work_summary(
    summary: &acpc_protocol::remote_work::RemoteWorkSummary,
) -> Result<Value, ApiError> {
    let mut encoded = serde_json::to_value(summary)
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, ENCODING_FAILED))?;
    let (choices, native) = summary.controls.effective_mode_choices();
    if let Some(controls) = encoded.get_mut("controls") {
        controls["mode_choices"] = serde_json::to_value(&choices)
            .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, ENCODING_FAILED))?;
        controls["mode_choices_native"] = json!(native);
    }
    Ok(encoded)
}

async fn list_works(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let works = auth.remote_works.list(&owner).await;
    let encoded = works
        .iter()
        .map(encode_work_summary)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(Value::Array(encoded)))
}

#[cfg(target_os = "linux")]
async fn create_hosted_work(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    body: Result<Json<CreateWorkBody>, JsonRejection>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let body = json_body(body)?;
    let title = body
        .title
        .unwrap_or_else(|| t!(FALLBACK_HOSTED_WORK_TITLE).into_owned());
    let runtime = auth
        .runtime
        .as_ref()
        .ok_or(ApiError(
            StatusCode::NOT_FOUND,
            HOSTED_WORKS_RUNTIME_UNAVAILABLE,
        ))?
        .clone();
    let push = auth.web_push.clone();
    let works = auth.remote_works.clone();
    let created =
        commit(async move { works.create_hosted(owner, title, runtime, push).await }).await?;
    Ok((
        StatusCode::CREATED,
        Json(
            serde_json::to_value(created)
                .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, ENCODING_FAILED))?,
        ),
    ))
}

#[cfg(not(target_os = "linux"))]
async fn create_hosted_work(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    body: Result<Json<CreateWorkBody>, JsonRejection>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    hosted_auth::authenticated_email(&auth, &headers).await?;
    let _ = json_body(body)?.title;
    Err(ApiError(
        StatusCode::NOT_FOUND,
        HOSTED_WORKS_RUNTIME_UNAVAILABLE,
    ))
}

async fn close_work(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
) -> Result<StatusCode, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    auth.remote_works.close(&owner, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn work_events(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<EventsQuery>, QueryRejection>,
) -> Result<Json<Value>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let after_seq = query_value(query)?.after_seq.unwrap_or(0);
    if after_seq < 0 {
        return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_REPLAY_CURSOR));
    }
    let events = auth.remote_works.replay(&owner, id, after_seq).await?;
    Ok(Json(serde_json::to_value(events).map_err(|_| {
        ApiError(StatusCode::INTERNAL_SERVER_ERROR, ENCODING_FAILED)
    })?))
}

async fn work_snapshot(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<Value>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let snapshot = auth.remote_works.snapshot(&owner, id).await?;
    let encoded = serde_json::to_value(&snapshot)
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, ENCODING_FAILED))?;
    Ok(Json(encoded))
}

async fn work_stream(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<EventsQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    let feed = work_feed(auth, headers, id, query).await?;
    Ok(hosted_stream::sse(feed))
}

async fn work_websocket(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<EventsQuery>, QueryRejection>,
    upgrade: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let feed = work_feed(auth, headers, id, query).await?;
    Ok(hosted_stream::websocket(upgrade, feed))
}

async fn work_feed(
    auth: HostedAuth,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<EventsQuery>, QueryRejection>,
) -> Result<hosted_stream::HostedFeed, ApiError> {
    let access = StreamAccess::open(auth.clone(), &headers).await?;
    let id = path_value(id)?;
    let seq = parse_cursor(query_value(query)?.after_seq, &headers)?;
    let owner = access.owner().to_owned();
    let (changes, closed) = auth.remote_works.stream_handles(&owner, id).await?;
    let initial = auth.remote_works.replay(&owner, id, seq).await?;
    let works = auth.remote_works.clone();
    Ok(hosted_stream::feed(
        access,
        seq,
        initial,
        changes,
        Some(closed),
        move |cursor| {
            let works = works.clone();
            let owner = owner.clone();
            async move { works.replay(&owner, id, cursor).await }
        },
    ))
}

async fn submit_prompt(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<PromptBody>, JsonRejection>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let body = json_body(body)?;
    if body.text.trim().is_empty() {
        return Err(ApiError(StatusCode::BAD_REQUEST, PROMPT_MUST_NOT_BE_EMPTY));
    }
    let reply = auth
        .remote_works
        .dispatch(
            &owner,
            id,
            BridgeServerMessage::SubmitPrompt {
                request_id: Uuid::new_v4(),
                text: body.text,
            },
        )
        .await?;
    Ok((StatusCode::ACCEPTED, Json(reply)))
}

async fn cancel_turn(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    ids: Result<Path<(Uuid, Uuid)>, PathRejection>,
) -> Result<Json<Value>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let (id, turn_id) = path_value(ids)?;
    let reply = auth
        .remote_works
        .dispatch(
            &owner,
            id,
            BridgeServerMessage::CancelTurn {
                request_id: Uuid::new_v4(),
                turn_id,
            },
        )
        .await?;
    Ok(Json(reply))
}

async fn resolve_permission(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    ids: Result<Path<(Uuid, Uuid)>, PathRejection>,
    body: Result<Json<PermissionBody>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let (id, decision_id) = path_value(ids)?;
    let body = json_body(body)?;
    let reply = auth
        .remote_works
        .dispatch(
            &owner,
            id,
            BridgeServerMessage::ResolvePermission {
                request_id: Uuid::new_v4(),
                decision_id,
                decision: body.decision,
            },
        )
        .await?;
    Ok(Json(reply))
}

async fn get_form(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    ids: Result<Path<(Uuid, Uuid)>, PathRejection>,
) -> Result<Json<Value>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let (id, decision_id) = path_value(ids)?;
    let payload = auth
        .remote_works
        .dispatch(
            &owner,
            id,
            BridgeServerMessage::GetForm {
                request_id: Uuid::new_v4(),
                decision_id,
            },
        )
        .await?;
    Ok(Json(payload))
}

async fn resolve_form(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    ids: Result<Path<(Uuid, Uuid)>, PathRejection>,
    body: Result<Json<FormDecision>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let (id, decision_id) = path_value(ids)?;
    let decision = json_body(body)?;
    let reply = auth
        .remote_works
        .dispatch(
            &owner,
            id,
            BridgeServerMessage::ResolveForm {
                request_id: Uuid::new_v4(),
                decision_id,
                decision,
            },
        )
        .await?;
    Ok(Json(reply))
}

async fn switch_harness(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<SwitchBody>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let body = json_body(body)?;
    let reply = auth
        .remote_works
        .dispatch(
            &owner,
            id,
            BridgeServerMessage::SwitchHarness {
                request_id: Uuid::new_v4(),
                harness: body.harness,
            },
        )
        .await?;
    Ok(Json(reply))
}

async fn search_models(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<ModelQuery>, QueryRejection>,
) -> Result<Json<Value>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let q = query_value(query)?.q.unwrap_or_default();
    let summary = auth.remote_works.summary(&owner, id).await?;
    let result = summary.controls.search_models(&q);
    Ok(Json(serde_json::to_value(result).map_err(|_| {
        ApiError(StatusCode::INTERNAL_SERVER_ERROR, ENCODING_FAILED)
    })?))
}

async fn search_files(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<RemoteFilesQuery>, QueryRejection>,
) -> Result<Json<Value>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let query = query_value(query)?;
    let q = query.q.unwrap_or_default();
    if invalid_file_query(&q) {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            crate::strings::INVALID_FILE_QUERY,
        ));
    }
    let summary = auth.remote_works.summary(&owner, id).await?;
    if summary.origin != acpc_protocol::remote_work::RemoteWorkOrigin::Local
        || !summary
            .bridge_capabilities
            .iter()
            .any(|capability| capability == "file_search")
    {
        return Err(ApiError(
            StatusCode::NOT_IMPLEMENTED,
            REMOTE_PEER_NO_FILE_SEARCH,
        ));
    }
    let reply = auth
        .remote_works
        .dispatch(
            &owner,
            id,
            BridgeServerMessage::SearchFiles {
                request_id: Uuid::new_v4(),
                q,
                limit: query.limit.unwrap_or(30).clamp(1, 30),
            },
        )
        .await?;
    Ok(Json(reply))
}
