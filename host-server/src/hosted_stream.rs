use std::collections::VecDeque;
use std::pin::Pin;
use std::time::Duration;

#[cfg(target_os = "linux")]
use acpc_core::EventSubscription;
use acpc_protocol::events::SessionEvent;
use axum::http::{HeaderMap, StatusCode};
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures_util::{Stream, StreamExt, stream};
use tokio::sync::watch;
use tokio::time::timeout;

use crate::ApiError;
use crate::hosted_auth::{self, HostedAuth, OpenStream, SessionRecord};

pub(crate) struct StreamAccess {
    auth: HostedAuth,
    record: SessionRecord,
    session: watch::Receiver<()>,
    stream: OpenStream,
}

impl StreamAccess {
    pub(crate) async fn open(auth: HostedAuth, headers: &HeaderMap) -> Result<Self, ApiError> {
        let record = hosted_auth::authenticate_session(&auth, headers).await?;
        let session = auth
            .state
            .lock()
            .await
            .watch_session(&record)
            .ok_or(ApiError(
                StatusCode::UNAUTHORIZED,
                crate::strings::UNAUTHORIZED,
            ))?;
        let stream = auth.open_streams.open(&record.subject);
        Ok(Self {
            auth,
            record,
            session,
            stream,
        })
    }

    pub(crate) fn owner(&self) -> &str {
        &self.record.subject
    }

    pub(crate) async fn valid(&self) -> bool {
        !self.stream.is_ended()
            && self
                .auth
                .state
                .lock()
                .await
                .validate_session(&self.record, jsonwebtoken::get_current_timestamp())
    }

    pub(crate) async fn ended(&mut self) {
        let remaining = self
            .record
            .expires_at
            .saturating_sub(jsonwebtoken::get_current_timestamp());
        tokio::select! {
            _ = timeout(Duration::from_secs(remaining), self.session.changed()) => {}
            () = self.stream.ended() => {}
        }
    }
}

pub(crate) trait StreamedEvent: Send + 'static {
    fn seq(&self) -> i64;
    fn encoded(&self) -> serde_json::Result<String>;
}

impl StreamedEvent for SessionEvent {
    fn seq(&self) -> i64 {
        self.seq
    }

    fn encoded(&self) -> serde_json::Result<String> {
        serde_json::to_string(self)
    }
}

pub(crate) type HostedFeed<T = SessionEvent> = Pin<Box<dyn Stream<Item = T> + Send>>;

pub(crate) fn feed<T: StreamedEvent, F>(
    access: StreamAccess,
    after_seq: i64,
    initial: Vec<T>,
    changes: watch::Receiver<()>,
    closed: Option<watch::Receiver<bool>>,
    load: impl FnMut(i64) -> F + Send + 'static,
) -> HostedFeed<T>
where
    F: std::future::Future<Output = Result<Vec<T>, ApiError>> + Send + 'static,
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
        |(mut access, mut cursor, mut queue, mut changes, mut closed, mut load, mut load_next)| async move {
            loop {
                if let Some(closed) = &closed
                    && (*closed.borrow() || closed.has_changed().is_err())
                {
                    return None;
                }
                if !access.valid().await {
                    return None;
                }
                if let Some(stored) = queue.pop_front() {
                    cursor = stored.seq();
                    return Some((
                        stored,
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
                    () = access.ended() => return None,
                }
            }
        },
    );
    Box::pin(stream)
}

#[cfg(target_os = "linux")]
pub(crate) fn subscription_feed(
    access: StreamAccess,
    subscription: EventSubscription,
    closed: Option<watch::Receiver<bool>>,
) -> HostedFeed {
    let state = (access, subscription, VecDeque::new(), closed);
    let stream = stream::unfold(
        state,
        |(mut access, mut subscription, mut queue, mut closed)| async move {
            loop {
                if let Some(closed) = &closed
                    && (*closed.borrow() || closed.has_changed().is_err())
                {
                    return None;
                }
                if !access.valid().await {
                    return None;
                }
                if let Some(stored) = queue.pop_front() {
                    return Some((stored, (access, subscription, queue, closed)));
                }
                tokio::select! {
                    batch = subscription.next_batch() => {
                        match batch {
                            Ok(batch) => queue.extend(batch.iter().cloned()),
                            Err(_) => return None,
                        }
                    }
                    _ = wait_closed(&mut closed) => return None,
                    () = access.ended() => return None,
                }
            }
        },
    );
    Box::pin(stream)
}

pub(crate) fn sse<T: StreamedEvent>(feed: HostedFeed<T>) -> Response {
    let stream = feed.map(|stored| {
        stored.encoded().map(|encoded| {
            SseEvent::default()
                .event("session_event")
                .id(stored.seq().to_string())
                .data(encoded)
        })
    });
    Sse::new(stream)
        .keep_alive(
            KeepAlive::new()
                .interval(Duration::from_secs(15))
                .text("keepalive"),
        )
        .into_response()
}

async fn wait_closed(closed: &mut Option<watch::Receiver<bool>>) {
    if let Some(closed) = closed {
        let _ = closed.changed().await;
    } else {
        std::future::pending::<()>().await;
    }
}
