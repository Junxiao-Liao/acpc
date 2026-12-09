use acpc_protocol::events::SessionEvent;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::ws::WebSocketUpgrade;
use axum::extract::{Extension, Json, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::{Router, routing};
use uuid::Uuid;

use super::page::{self, PageQuery};
use super::records::{ChatInput, ChatRecord, ProjectInput, ProjectRecord, valid_title};
use super::store::CloudCatalog;
use crate::ApiError;
use crate::event_cursor::{EventsQuery, parse_cursor};
use crate::extract::{json_body, path_value, query_value};
use crate::hosted_auth::{self, HostedAuth};
use crate::mutation::commit;
use crate::{hosted_stream, hosted_stream::StreamAccess};

pub(super) fn catalog_router(catalog: CloudCatalog) -> Router<HostedAuth> {
    let router = Router::new()
        .route(
            "/api/cloud/projects",
            routing::post(create_project).get(list_projects),
        )
        .route(
            "/api/cloud/catalog/changes",
            routing::get(super::change_stream::changes),
        )
        .route(
            "/api/cloud/chats",
            routing::post(create_chat).get(list_chats),
        )
        .route("/api/cloud/chats/{id}/events", routing::get(chat_events))
        .route("/api/cloud/chats/{id}/stream", routing::get(chat_stream))
        .route("/api/cloud/chats/{id}/ws", routing::get(chat_websocket));
    configure_turns(router).layer(Extension(catalog))
}

#[cfg(target_os = "linux")]
fn configure_turns(router: Router<HostedAuth>) -> Router<HostedAuth> {
    router
        .route(
            "/api/cloud/chats/{id}/prompts",
            routing::post(super::turn::submit),
        )
        .layer(Extension(super::turn_admission::TurnAdmission::default()))
}

#[cfg(not(target_os = "linux"))]
fn configure_turns(router: Router<HostedAuth>) -> Router<HostedAuth> {
    router
}

async fn chat_stream(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<EventsQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    let feed = chat_feed(auth, catalog, headers, id, query).await?;
    Ok(hosted_stream::sse(feed))
}

async fn chat_websocket(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<EventsQuery>, QueryRejection>,
    upgrade: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let feed = chat_feed(auth, catalog, headers, id, query).await?;
    Ok(hosted_stream::websocket(upgrade, feed))
}

async fn chat_feed(
    auth: HostedAuth,
    catalog: CloudCatalog,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<EventsQuery>, QueryRejection>,
) -> Result<hosted_stream::HostedFeed, ApiError> {
    let access = StreamAccess::open(auth, &headers).await?;
    let id = path_value(id)?;
    let seq = parse_cursor(query_value(query)?.after_seq, &headers)?;
    let owner = access.owner().to_owned();
    let changes = catalog.watch();
    let initial = catalog.replay(&owner, id, seq).await?;
    Ok(hosted_stream::feed(
        access,
        seq,
        initial,
        changes,
        None,
        move |seq| {
            let catalog = catalog.clone();
            let owner = owner.clone();
            async move { catalog.replay(&owner, id, seq).await }
        },
    ))
}

async fn chat_events(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<EventsQuery>, QueryRejection>,
) -> Result<Json<Vec<SessionEvent>>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let query = query_value(query)?;
    let after_seq = query.after_seq.unwrap_or(0);
    if after_seq < 0 {
        return Err(ApiError(StatusCode::BAD_REQUEST, "invalid replay cursor"));
    }
    let events = catalog.replay(&owner, id, after_seq).await?;
    Ok(Json(events))
}

async fn create_project(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    body: Result<Json<ProjectInput>, JsonRejection>,
) -> Result<(StatusCode, Json<ProjectRecord>), ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let body = json_body(body)?;
    let title =
        valid_title(&body.title).ok_or(ApiError(StatusCode::BAD_REQUEST, "invalid title"))?;
    let instructions = body.instructions.unwrap_or_default();
    if instructions.len() > 3000
        || instructions
            .chars()
            .any(|ch| ch.is_control() && ch != '\n' && ch != '\t')
    {
        return Err(ApiError(StatusCode::BAD_REQUEST, "invalid instructions"));
    }
    let record =
        commit(async move { catalog.create_project(owner, title, instructions).await }).await?;
    Ok((StatusCode::CREATED, Json(record)))
}

async fn list_projects(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    query: Result<Query<PageQuery>, QueryRejection>,
) -> Result<Json<Vec<ProjectRecord>>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let records = catalog.list_projects(owner, page::parse(query)?).await?;
    Ok(Json(records))
}

async fn create_chat(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    body: Result<Json<ChatInput>, JsonRejection>,
) -> Result<(StatusCode, Json<ChatRecord>), ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let body = json_body(body)?;
    let title =
        valid_title(&body.title).ok_or(ApiError(StatusCode::BAD_REQUEST, "invalid title"))?;
    let project_id = body.project_id;
    let record = commit(async move { catalog.create_chat(owner, project_id, title).await }).await?;
    Ok((StatusCode::CREATED, Json(record)))
}

async fn list_chats(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    query: Result<Query<PageQuery>, QueryRejection>,
) -> Result<Json<Vec<ChatRecord>>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let records = catalog.list_chats(owner, page::parse(query)?).await?;
    Ok(Json(records))
}
