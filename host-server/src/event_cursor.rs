use std::collections::VecDeque;
use std::time::Duration;

use acpc_core::LocalEventStore;
use acpc_protocol::events::SessionEvent;
use axum::http::{HeaderMap, StatusCode};
use serde::Deserialize;
use tokio::sync::watch;
use tokio::time::sleep;
use uuid::Uuid;

use crate::ApiError;
use crate::extract::replay_error;

#[derive(Deserialize)]
pub(crate) struct EventsQuery {
    pub after_seq: Option<i64>,
}

pub(crate) struct EventCursor {
    store: LocalEventStore,
    changes: watch::Receiver<()>,
    logical_session_id: Uuid,
    cursor: i64,
    pending: VecDeque<SessionEvent>,
}

impl EventCursor {
    pub(crate) async fn open(
        store: LocalEventStore,
        logical_session_id: Uuid,
        cursor: i64,
    ) -> Result<Self, ApiError> {
        if cursor < 0 {
            return Err(ApiError(StatusCode::BAD_REQUEST, "invalid replay cursor"));
        }
        let changes = store.watch();
        if !store
            .exists(logical_session_id)
            .await
            .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "event replay failed"))?
        {
            return Err(ApiError(StatusCode::NOT_FOUND, "unknown session"));
        }
        let initial = store
            .replay(logical_session_id, cursor)
            .await
            .map_err(replay_error)?;
        Ok(Self {
            store,
            changes,
            logical_session_id,
            cursor,
            pending: initial.into(),
        })
    }

    pub(crate) async fn next(&mut self) -> anyhow::Result<SessionEvent> {
        loop {
            if let Some(event) = self.pending.pop_front() {
                self.cursor = event.seq;
                return Ok(event);
            }
            let events = self
                .store
                .replay(self.logical_session_id, self.cursor)
                .await?;
            if events.is_empty() {
                tokio::select! {
                    changed = self.changes.changed() => {
                        if changed.is_err() {
                            sleep(Duration::from_secs(1)).await;
                        }
                    }
                    _ = sleep(Duration::from_secs(1)) => {}
                }
            } else {
                self.pending.extend(events);
            }
        }
    }
}

pub(crate) fn parse_cursor(after_seq: Option<i64>, headers: &HeaderMap) -> Result<i64, ApiError> {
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
