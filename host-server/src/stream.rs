use std::convert::Infallible;
use std::time::Duration;

use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use futures_util::stream;
use uuid::Uuid;

use crate::event_cursor::{EventCursor, EventsQuery, parse_cursor};
use crate::extract::{path_value, query_value};
use crate::{ApiError, HostState};

pub(crate) async fn stream_events(
    State(state): State<HostState>,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<EventsQuery>, QueryRejection>,
    headers: HeaderMap,
) -> Result<Sse<impl futures_util::Stream<Item = Result<SseEvent, Infallible>>>, ApiError> {
    let id = path_value(id)?;
    let query = query_value(query)?;
    let initial_cursor = parse_cursor(query.after_seq, &headers)?;
    let cursor = EventCursor::open(state.store.clone(), id, initial_cursor).await?;
    let stream = stream::unfold(cursor, |mut cursor| async move {
        let stored = cursor.next().await.ok()?;
        let encoded = serde_json::to_string(&stored).ok()?;
        let seq = stored.seq;
        let event = SseEvent::default()
            .event("session_event")
            .id(seq.to_string())
            .data(encoded);
        Some((Ok::<SseEvent, Infallible>(event), cursor))
    });
    Ok(Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keepalive"),
    ))
}
