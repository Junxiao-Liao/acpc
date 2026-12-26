use std::convert::Infallible;
use std::time::Duration;

use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{Extension, Json, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures_util::stream;
use tokio::sync::watch;
use uuid::Uuid;

use crate::ApiError;
use crate::cloud_catalog::chat_turns::attempt_store::{latest_attempt, load_attempt};
use crate::cloud_catalog::chat_turns::live_turns::LiveTurns;
use crate::cloud_catalog::chat_turns::preview::{
    AttemptState, Preview, PreviewEvent, PreviewReader,
};
use crate::cloud_catalog::store::CloudCatalog;
use crate::cloud_catalog::strings::HOSTED_CHAT_ATTEMPT_NOT_FOUND;
use crate::extract::{path_value, query_value};
use crate::hosted_auth::HostedAuth;
use crate::hosted_stream::StreamAccess;

#[derive(serde::Deserialize)]
pub(crate) struct AttemptQuery {
    request_id: Uuid,
}

pub(crate) async fn get_attempt(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<AttemptQuery>, QueryRejection>,
) -> Result<Json<AttemptState>, ApiError> {
    let owner = crate::hosted_auth::authenticated_email(&auth, &headers).await?;
    let chat = path_value(id)?;
    let AttemptQuery { request_id } = query_value(query)?;
    if let Some(running) = catalog.live_turns.state(&owner, chat, request_id) {
        return Ok(Json(running));
    }
    let known = load_attempt(&catalog, &owner, chat, request_id)
        .await?
        .ok_or(ApiError(
            StatusCode::NOT_FOUND,
            HOSTED_CHAT_ATTEMPT_NOT_FOUND,
        ))?;
    Ok(Json(known.into()))
}

struct PreviewSubscription {
    turns: LiveTurns,
    owner: String,
    chat: Uuid,
    changes: Option<watch::Receiver<Preview>>,
}

impl PreviewSubscription {
    async fn changed(&mut self) -> Option<&mut watch::Receiver<Preview>> {
        let changes = self.changes.as_mut()?;
        changes.changed().await.ok()?;
        Some(changes)
    }
}

impl Drop for PreviewSubscription {
    fn drop(&mut self) {
        drop(self.changes.take());
        self.turns.unsubscribed(&self.owner, self.chat);
    }
}

pub(crate) async fn preview(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
) -> Result<Response, ApiError> {
    let access = StreamAccess::open(auth, &headers).await?;
    let owner = access.owner().to_owned();
    let chat = path_value(id)?;
    catalog.chat_exists(&owner, chat).await?;
    let (mut changes, is_running) = catalog.live_turns.subscribe(&owner, chat);
    let mut reader = PreviewReader::default();
    let first = if is_running {
        reader.read(&changes.borrow_and_update())
    } else {
        latest_attempt(&catalog, &owner, chat)
            .await?
            .map_or_else(AttemptState::idle, AttemptState::from)
            .into()
    };
    let subscription = PreviewSubscription {
        turns: catalog.live_turns,
        owner,
        chat,
        changes: Some(changes),
    };
    let stream = stream::unfold(
        (access, subscription, reader, Some(first)),
        |(mut access, mut subscription, mut reader, first)| async move {
            let event = if let Some(first) = first {
                first
            } else {
                tokio::select! {
                    changes = subscription.changed() => reader.read(&changes?.borrow_and_update()),
                    () = access.ended() => return None,
                }
            };
            access.valid().await.then(|| {
                let sent = Ok::<SseEvent, Infallible>(sse_event(&event));
                (sent, (access, subscription, reader, None))
            })
        },
    );
    Ok(Sse::new(stream)
        .keep_alive(
            KeepAlive::new()
                .interval(Duration::from_secs(15))
                .text("keepalive"),
        )
        .into_response())
}

fn sse_event(event: &PreviewEvent) -> SseEvent {
    SseEvent::default()
        .event("preview")
        .data(serde_json::to_string(event).unwrap_or_else(|_| "{}".to_owned()))
}
