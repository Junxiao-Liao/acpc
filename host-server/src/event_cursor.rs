use std::collections::VecDeque;

use acpc_core::{EventSubscription, LocalEventStore};
use acpc_protocol::events::SessionEvent;
use axum::http::{HeaderMap, StatusCode};
use serde::Deserialize;
use uuid::Uuid;

use crate::ApiError;

#[derive(Deserialize)]
pub(crate) struct EventsQuery {
    pub after_seq: Option<i64>,
}

pub(crate) struct EventCursor {
    subscription: EventSubscription,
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
        let subscription = store
            .subscribe(logical_session_id, cursor)
            .await
            .map_err(|error| {
                if error.to_string().contains("unknown logical session") {
                    ApiError(StatusCode::NOT_FOUND, "unknown session")
                } else if error.to_string().contains("ahead of committed history") {
                    ApiError(StatusCode::BAD_REQUEST, "invalid replay cursor")
                } else {
                    ApiError(StatusCode::INTERNAL_SERVER_ERROR, "event replay failed")
                }
            })?;
        Ok(Self {
            subscription,
            pending: VecDeque::new(),
        })
    }

    pub(crate) async fn next(&mut self) -> anyhow::Result<SessionEvent> {
        loop {
            if let Some(event) = self.pending.pop_front() {
                return Ok(event);
            }
            let batch = self.subscription.next_batch().await?;
            self.pending.extend(batch.iter().cloned());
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
