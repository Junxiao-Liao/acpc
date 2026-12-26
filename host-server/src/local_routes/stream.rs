use std::convert::Infallible;
use std::time::Duration;

use acpc_core::encode_bridge_event;
use acpc_protocol::events::SessionEvent;
use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use futures_util::stream;
use serde::Deserialize;
use serde_json::json;
use tokio::sync::watch;
use uuid::Uuid;

use crate::event_cursor::{EventCursor, parse_cursor};
use crate::extract::{path_value, query_value};
use crate::{ApiError, HostState};

#[derive(Deserialize)]
pub(crate) struct StreamQuery {
    after_seq: Option<i64>,
    #[serde(default)]
    for_bridge: bool,
}

struct Follower {
    id: Uuid,
    cursor: EventCursor,
    encode: fn(&SessionEvent) -> serde_json::Result<String>,
    problems: Option<watch::Receiver<Option<String>>>,
    shown_problem: Option<String>,
}

impl Follower {
    async fn next(&mut self) -> Option<SseEvent> {
        tokio::select! {
            stored = self.cursor.next() => {
                let stored = stored.ok()?;
                let encoded = (self.encode)(&stored).ok()?;
                let event = SseEvent::default()
                    .event("session_event")
                    .id(stored.seq.to_string())
                    .data(encoded);
                Some(event)
            }
            problem = changed_problem(&mut self.problems, &self.shown_problem) => {
                self.shown_problem.clone_from(&problem);
                let update = json!({
                    "logical_session_id": self.id,
                    "seq": 0,
                    "kind": "storage_problem",
                    "error": problem,
                });
                Some(SseEvent::default().event("storage_problem").data(update.to_string()))
            }
        }
    }
}

async fn changed_problem(
    problems: &mut Option<watch::Receiver<Option<String>>>,
    shown: &Option<String>,
) -> Option<String> {
    let changed = match problems {
        Some(problems) => problems
            .wait_for(|problem| problem != shown)
            .await
            .map(|problem| problem.clone())
            .ok(),
        None => None,
    };
    match changed {
        Some(problem) => problem,
        None => std::future::pending().await,
    }
}

pub(crate) async fn stream_events(
    State(state): State<HostState>,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<StreamQuery>, QueryRejection>,
    headers: HeaderMap,
) -> Result<Sse<impl futures_util::Stream<Item = Result<SseEvent, Infallible>>>, ApiError> {
    let id = path_value(id)?;
    let query = query_value(query)?;
    let initial_cursor = parse_cursor(query.after_seq, &headers)?;
    let cursor = EventCursor::open(state.store.clone(), id, initial_cursor).await?;
    let follower = Follower {
        id,
        cursor,
        encode: if query.for_bridge {
            encode_bridge_event
        } else {
            |event: &SessionEvent| serde_json::to_string(event)
        },
        problems: (!query.for_bridge).then(|| state.store.storage_problem()),
        shown_problem: None,
    };
    let stream = stream::unfold(follower, |mut follower| async move {
        let event = follower.next().await?;
        Some((Ok::<SseEvent, Infallible>(event), follower))
    });
    Ok(Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keepalive"),
    ))
}
