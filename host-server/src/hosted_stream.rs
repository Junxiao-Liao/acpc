use std::collections::VecDeque;
use std::convert::Infallible;
use std::pin::Pin;
use std::time::Duration;

use acpc_protocol::events::SessionEvent;
use axum::http::{HeaderMap, StatusCode};
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use futures_util::{Stream, stream};
use tokio::sync::{OwnedSemaphorePermit, watch};
use tokio::time::sleep;

use crate::ApiError;
use crate::hosted_auth::{self, HostedAuth, SessionRecord};

pub(crate) type HostedSse = Sse<Pin<Box<dyn Stream<Item = Result<SseEvent, Infallible>> + Send>>>;

pub(crate) struct StreamAccess {
    auth: HostedAuth,
    record: SessionRecord,
    _slot: OwnedSemaphorePermit,
}

impl StreamAccess {
    pub(crate) async fn open(auth: HostedAuth, headers: &HeaderMap) -> Result<Self, ApiError> {
        let record = hosted_auth::authenticate_session(&auth, headers).await?;
        let slot =
            auth.stream_slots.clone().try_acquire_owned().map_err(|_| {
                ApiError(StatusCode::TOO_MANY_REQUESTS, "hosted stream limit reached")
            })?;
        Ok(Self {
            auth,
            record,
            _slot: slot,
        })
    }

    pub(crate) fn owner(&self) -> &str {
        &self.record.subject
    }
}

pub(crate) fn events<F>(
    access: StreamAccess,
    after_seq: i64,
    initial: Vec<SessionEvent>,
    changes: watch::Receiver<()>,
    closed: Option<watch::Receiver<bool>>,
    load: impl FnMut(i64) -> F + Send + 'static,
) -> HostedSse
where
    F: std::future::Future<Output = Result<Vec<SessionEvent>, ApiError>> + Send + 'static,
{
    let state = (
        access,
        after_seq,
        VecDeque::from(initial),
        changes,
        closed,
        load,
        true,
    );
    let stream = stream::unfold(
        state,
        |(access, mut cursor, mut queue, mut changes, mut closed, mut load, mut load_next)| async move {
            loop {
                if let Some(closed) = &closed
                    && (*closed.borrow() || closed.has_changed().is_err())
                {
                    return None;
                }
                let valid = access
                    .auth
                    .state
                    .lock()
                    .await
                    .validate_session(&access.record, jsonwebtoken::get_current_timestamp());
                if !valid {
                    return None;
                }
                if let Some(stored) = queue.pop_front() {
                    cursor = stored.seq;
                    let encoded = serde_json::to_string(&stored).ok()?;
                    let event = SseEvent::default()
                        .event("session_event")
                        .id(stored.seq.to_string())
                        .data(encoded);
                    return Some((
                        Ok::<SseEvent, Infallible>(event),
                        (access, cursor, queue, changes, closed, load, load_next),
                    ));
                }
                if load_next {
                    let events = load(cursor).await.ok()?;
                    queue.extend(events);
                    load_next = !queue.is_empty();
                    if !queue.is_empty() {
                        continue;
                    }
                }
                tokio::select! {
                    changed = changes.changed() => {
                        if changed.is_err() {
                            return None;
                        }
                        load_next = true;
                    }
                    _ = wait_closed(&mut closed) => return None,
                    _ = sleep(Duration::from_secs(1)) => {}
                }
            }
        },
    );
    let stream: Pin<Box<dyn Stream<Item = Result<SseEvent, Infallible>> + Send>> = Box::pin(stream);
    Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keepalive"),
    )
}

async fn wait_closed(closed: &mut Option<watch::Receiver<bool>>) {
    if let Some(closed) = closed {
        let _ = closed.changed().await;
    } else {
        std::future::pending::<()>().await;
    }
}
