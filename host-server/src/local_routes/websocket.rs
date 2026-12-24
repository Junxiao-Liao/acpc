use std::time::Duration;

use acpc_protocol::events::SessionEvent;
use axum::body::Bytes;
use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::ws::{CloseFrame, Message, Utf8Bytes, WebSocket, WebSocketUpgrade, close_code};
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::Response;
use futures_util::{Stream, StreamExt, stream};
use rust_i18n::t;
use tokio::time::{Instant, timeout};
use uuid::Uuid;

use crate::event_cursor::{EventCursor, EventsQuery, parse_cursor};
use crate::extract::{path_value, query_value};
use crate::strings::{PONG_TIMEOUT, READ_ONLY_STREAM};
use crate::{ApiError, HostState};

pub(crate) async fn stream_events(
    State(state): State<HostState>,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<EventsQuery>, QueryRejection>,
    headers: HeaderMap,
    websocket: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let id = path_value(id)?;
    let query = query_value(query)?;
    let initial_cursor = parse_cursor(query.after_seq, &headers)?;
    let cursor = EventCursor::open(state.store.clone(), id, initial_cursor).await?;
    let feed = stream::unfold(cursor, |mut cursor| async move {
        let event = cursor.next().await.ok()?;
        Some((event, cursor))
    });
    Ok(websocket
        .max_message_size(4096)
        .max_frame_size(4096)
        .on_upgrade(move |socket| send_events(socket, feed)))
}

pub(crate) async fn send_events(
    mut socket: WebSocket,
    events: impl Stream<Item = SessionEvent> + Send,
) {
    tokio::pin!(events);
    let mut heartbeat = tokio::time::interval_at(
        Instant::now() + Duration::from_secs(15),
        Duration::from_secs(15),
    );
    let mut awaiting_pong = false;
    loop {
        tokio::select! {
            inbound = socket.recv() => {
                match inbound {
                    Some(Ok(message)) if nonempty_application_message(&message) => {
                        let frame = CloseFrame {
                            code: close_code::POLICY,
                            reason: Utf8Bytes::from(t!(READ_ONLY_STREAM).into_owned()),
                        };
                        let _ = send_bounded(&mut socket, Message::Close(Some(frame))).await;
                        return;
                    }
                    Some(Ok(Message::Pong(payload))) if payload.as_ref() == b"acpc" => {
                        awaiting_pong = false;
                    }
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return,
                    Some(Ok(_)) => {}
                }
            }
            event = events.next() => {
                let Some(event) = event else {
                    let frame = CloseFrame {
                        code: close_code::NORMAL,
                        reason: Utf8Bytes::default(),
                    };
                    let _ = send_bounded(&mut socket, Message::Close(Some(frame))).await;
                    return;
                };
                let Ok(encoded) = serde_json::to_string(&event) else {
                    return;
                };
                if !send_bounded(&mut socket, Message::Text(encoded.into())).await {
                    return;
                }
            }
            _ = heartbeat.tick() => {
                if awaiting_pong {
                    let frame = CloseFrame {
                        code: close_code::ERROR,
                        reason: Utf8Bytes::from(t!(PONG_TIMEOUT).into_owned()),
                    };
                    let _ = send_bounded(&mut socket, Message::Close(Some(frame))).await;
                    return;
                }
                if !send_bounded(&mut socket, Message::Ping(Bytes::from_static(b"acpc"))).await {
                    return;
                }
                awaiting_pong = true;
            }
        }
    }
}

fn nonempty_application_message(message: &Message) -> bool {
    matches!(message, Message::Text(text) if !text.is_empty())
        || matches!(message, Message::Binary(binary) if !binary.is_empty())
}

async fn send_bounded(socket: &mut WebSocket, message: Message) -> bool {
    timeout(Duration::from_secs(5), socket.send(message))
        .await
        .is_ok_and(|result| result.is_ok())
}
