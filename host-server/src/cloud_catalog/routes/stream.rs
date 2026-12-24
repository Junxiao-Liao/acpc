use acpc_protocol::events::SessionEvent;
use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::ws::WebSocketUpgrade;
use axum::extract::{Extension, Json, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use uuid::Uuid;

use crate::ApiError;
use crate::cloud_catalog::store::CloudCatalog;
use crate::cloud_catalog::strings::HOSTED_RUNTIME_UNAVAILABLE;
use crate::event_cursor::{EventsQuery, parse_cursor};
use crate::extract::{path_value, query_value};
use crate::hosted_auth::{self, HostedAuth};
use crate::hosted_stream::{self, StreamAccess};
use crate::strings::INVALID_REPLAY_CURSOR;

#[derive(serde::Deserialize)]
pub(super) struct HistoryQuery {
    before: Option<i64>,
}

pub(super) async fn chat_stream(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<EventsQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    let feed = chat_feed(auth, catalog, headers, id, query).await?;
    Ok(hosted_stream::sse(feed))
}

pub(super) async fn chat_websocket(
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

pub(super) async fn chat_feed(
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

pub(super) async fn chat_events(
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
        return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_REPLAY_CURSOR));
    }
    let events = catalog.replay(&owner, id, after_seq).await?;
    Ok(Json(events))
}

#[cfg(target_os = "linux")]
pub(super) async fn chat_history(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<HistoryQuery>, QueryRejection>,
) -> Result<Json<acpc_protocol::history::HistoryPage>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let query = query_value(query)?;
    let page = crate::cloud_catalog::chat_turns::history::history_page(&catalog, &owner, id, query.before).await?;
    Ok(Json(page))
}

#[cfg(not(target_os = "linux"))]
pub(super) async fn chat_history() -> Result<Json<acpc_protocol::history::HistoryPage>, ApiError> {
    Err(ApiError(StatusCode::NOT_FOUND, HOSTED_RUNTIME_UNAVAILABLE))
}
