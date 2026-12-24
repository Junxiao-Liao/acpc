use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use acpc_protocol::events::{Event, SessionEvent};
use axum::http::StatusCode;
use serde::Serialize;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::ApiError;
use crate::cloud_catalog::strings::CHAT_TURN_ALREADY_RUNNING;

const PREVIEW_LIMIT: usize = 64 * 1024;

pub(crate) type Key = (String, Uuid, Uuid);
pub(crate) type ChatKey = (String, Uuid);
pub(crate) type AttemptResult = Result<DurableTurnData, (u16, &'static str)>;

#[derive(Clone)]
pub(crate) struct DurableTurnData {
    pub events: Vec<SessionEvent>,
}

#[derive(Clone, Serialize)]
pub(crate) struct Preview {
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

pub(crate) struct ActiveAttempt {
    pub updates: watch::Sender<Preview>,
    pub result: Mutex<Option<AttemptResult>>,
    pub cancellation: CancellationToken,
}

pub(crate) fn active() -> &'static Mutex<HashMap<Key, Arc<ActiveAttempt>>> {
    static ACTIVE: OnceLock<Mutex<HashMap<Key, Arc<ActiveAttempt>>>> = OnceLock::new();
    ACTIVE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(crate) async fn shutdown_active_attempts() {
    let attempts = active()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .values()
        .cloned()
        .collect::<Vec<_>>();
    for attempt in attempts {
        attempt.cancellation.cancel();
    }
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        if active()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_empty()
        {
            break;
        }
        if tokio::time::Instant::now() >= deadline {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

pub(crate) async fn cancel_active_chat_attempts(owner: &str, chat: Uuid) -> Result<(), ApiError> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        let attempts = active()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .filter(|((active_owner, active_chat, _), _)| {
                active_owner == owner && *active_chat == chat
            })
            .map(|(_, attempt)| Arc::clone(attempt))
            .collect::<Vec<_>>();
        if attempts.is_empty() {
            return Ok(());
        }
        for attempt in attempts {
            attempt.cancellation.cancel();
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(ApiError(
                StatusCode::CONFLICT,
                CHAT_TURN_ALREADY_RUNNING,
            ));
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

pub(crate) fn channels() -> &'static Mutex<HashMap<ChatKey, watch::Sender<Preview>>> {
    static CHANNELS: OnceLock<Mutex<HashMap<ChatKey, watch::Sender<Preview>>>> = OnceLock::new();
    CHANNELS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(crate) fn idle() -> Preview {
    Preview {
        status: "idle",
        request_id: None,
        turn_id: None,
        text: None,
        head: None,
        error: None,
    }
}

pub(crate) fn chat_channel(owner: &str, chat: Uuid) -> watch::Sender<Preview> {
    let mut channels = channels()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    channels.retain(|_, channel| channel.receiver_count() != 0);
    channels
        .entry((owner.to_owned(), chat))
        .or_insert_with(|| watch::channel(idle()).0)
        .clone()
}

pub(crate) fn publish(owner: &str, chat: Uuid, active: &ActiveAttempt, preview: Preview) {
    active.updates.send_replace(preview.clone());
    chat_channel(owner, chat).send_replace(preview);
}

pub(crate) fn localized_preview(mut preview: Preview) -> Preview {
    if let Some(error) = preview.error {
        preview.error = Some(crate::localized_text(&error));
    }
    preview
}

pub(crate) fn final_text(events: &[SessionEvent]) -> Option<&str> {
    events.iter().rev().find_map(|event| match &event.event {
        Event::AgentUpdate { update }
            if matches!(
                update
                    .get("sessionUpdate")
                    .and_then(serde_json::Value::as_str),
                Some("agent_message" | "agent_message_chunk")
            ) =>
        {
            update
                .pointer("/content/text")
                .and_then(serde_json::Value::as_str)
        }
        _ => None,
    })
}

pub(crate) fn bounded_string(text: &str) -> String {
    if text.len() <= PREVIEW_LIMIT {
        return text.to_owned();
    }
    let mut end = PREVIEW_LIMIT;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

pub(crate) async fn wait_active(attempt: Arc<ActiveAttempt>) -> Result<DurableTurnData, ApiError> {
    let mut receiver = attempt.updates.subscribe();
    loop {
        if matches!(receiver.borrow().status, "saved" | "failed") {
            break;
        }
        if receiver.changed().await.is_err() {
            break;
        }
    }
    let result = attempt
        .result
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
        .ok_or_else(unavailable)?;
    result.map_err(|(status, message)| {
        ApiError(
            StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY),
            message,
        )
    })
}

fn unavailable() -> ApiError {
    crate::cloud_catalog::store::unavailable()
}
