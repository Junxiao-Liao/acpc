use std::collections::VecDeque;
use std::convert::Infallible;
use std::time::Duration;

use acpc_core::LocalEventStore;
use acpc_protocol::events::SessionEvent;
use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use futures_util::stream;
use serde::Deserialize;
use tokio::sync::watch;
use tokio::time::sleep;
use uuid::Uuid;

use crate::extract::{path_value, query_value, replay_error};
use crate::{ApiError, HostState};

#[derive(Deserialize)]
pub struct StreamQuery {
    after_seq: Option<i64>,
}

struct EventStreamState {
    store: LocalEventStore,
    changes: watch::Receiver<()>,
    logical_session_id: Uuid,
    cursor: i64,
    pending: VecDeque<SessionEvent>,
}

pub(crate) async fn stream_events(
    State(state): State<HostState>,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<StreamQuery>, QueryRejection>,
    headers: HeaderMap,
) -> Result<Sse<impl futures_util::Stream<Item = Result<SseEvent, Infallible>>>, ApiError> {
    let Path(id) = path_value(id)?;
    let Query(query) = query_value(query)?;
    let cursor = stream_cursor(query.after_seq, &headers)?;
    let changes = state.store.watch();
    if !state
        .store
        .exists(id)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "event replay failed"))?
    {
        return Err(ApiError(StatusCode::NOT_FOUND, "unknown session"));
    }
    let initial = state.store.replay(id, cursor).await.map_err(replay_error)?;
    let stream = stream::unfold(
        EventStreamState {
            store: state.store.clone(),
            changes,
            logical_session_id: id,
            cursor,
            pending: initial.into(),
        },
        |mut state| async move {
            next_sse_event(&mut state)
                .await
                .map(|event| (Ok::<SseEvent, Infallible>(event), state))
        },
    );
    Ok(Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keepalive"),
    ))
}

fn stream_cursor(after_seq: Option<i64>, headers: &HeaderMap) -> Result<i64, ApiError> {
    let query = after_seq.unwrap_or(0);
    if query < 0 {
        return Err(ApiError(StatusCode::BAD_REQUEST, "invalid replay cursor"));
    }
    let header = match headers.get("last-event-id") {
        Some(value) => {
            let value = value
                .to_str()
                .map_err(|_| ApiError(StatusCode::BAD_REQUEST, "invalid replay cursor"))?;
            value
                .parse::<i64>()
                .map_err(|_| ApiError(StatusCode::BAD_REQUEST, "invalid replay cursor"))?
        }
        None => 0,
    };
    if header < 0 {
        return Err(ApiError(StatusCode::BAD_REQUEST, "invalid replay cursor"));
    }
    Ok(query.max(header))
}

async fn next_sse_event(state: &mut EventStreamState) -> Option<SseEvent> {
    loop {
        if let Some(stored) = state.pending.front() {
            let encoded = serde_json::to_string(stored).ok()?;
            let seq = stored.seq;
            let event = SseEvent::default()
                .event("session_event")
                .id(seq.to_string())
                .data(encoded);
            let _ = state.pending.pop_front();
            state.cursor = seq;
            return Some(event);
        }
        match state
            .store
            .replay(state.logical_session_id, state.cursor)
            .await
        {
            Ok(events) if !events.is_empty() => state.pending.extend(events),
            Ok(_) => {
                tokio::select! {
                    changed = state.changes.changed() => {
                        if changed.is_err() {
                            sleep(Duration::from_secs(1)).await;
                        }
                    }
                    _ = sleep(Duration::from_secs(1)) => {}
                }
            }
            Err(_) => return None,
        }
    }
}
