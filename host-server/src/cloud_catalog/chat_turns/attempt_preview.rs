use std::convert::Infallible;
use std::time::Duration;

use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{Extension, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures_util::stream;
use uuid::Uuid;

use crate::ApiError;
use crate::cloud_catalog::chat_turns::attempt_state::{
    Preview, active, chat_channel, idle, localized_preview,
};
use crate::cloud_catalog::chat_turns::attempt_store::load_attempt;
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
) -> Result<axum::Json<Preview>, ApiError> {
    let owner = crate::hosted_auth::authenticated_email(&auth, &headers).await?;
    let chat = path_value(id)?;
    let query = query_value(query)?;
    if let Some(preview) = active_preview(&owner, chat, query.request_id) {
        return Ok(axum::Json(localized_preview(preview)));
    }
    let row = load_attempt(&catalog, &owner, chat, query.request_id)
        .await?
        .ok_or(ApiError(
            StatusCode::NOT_FOUND,
            HOSTED_CHAT_ATTEMPT_NOT_FOUND,
        ))?;
    Ok(axum::Json(localized_preview(Preview {
        status: match row.status.as_str() {
            "saved" => "saved",
            "failed" => "failed",
            _ => "unknown",
        },
        request_id: Some(query.request_id),
        turn_id: row.turn_id,
        text: row.text,
        head: row.head,
        error: row.error,
    })))
}

fn active_preview(owner: &str, chat: Uuid, request_id: Uuid) -> Option<Preview> {
    active()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(&(owner.to_owned(), chat, request_id))
        .map(|attempt| attempt.updates.borrow().clone())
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
    let head = latest_head(&catalog, &owner, chat).await?;
    catalog.validate_turn_admission(&owner, chat, head).await?;
    let receiver = chat_channel(&owner, chat).subscribe();
    let initial = latest_preview(&catalog, &owner, chat).await?;
    let stream = stream::unfold(
        (access, receiver, Some(initial)),
        |(access, mut receiver, initial)| async move {
            if let Some(preview) = initial {
                return Some((
                    Ok::<SseEvent, Infallible>(sse_event(preview)),
                    (access, receiver, None),
                ));
            }
            loop {
                tokio::select! {
                    changed = receiver.changed() => {
                        if changed.is_err() || !access.valid().await {
                            return None;
                        }
                        let preview = receiver.borrow().clone();
                        return Some((Ok(sse_event(preview)), (access, receiver, None)));
                    }
                    _ = tokio::time::sleep(Duration::from_secs(5)) => {
                        if !access.valid().await {
                            return None;
                        }
                    }
                }
            }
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

fn sse_event(preview: Preview) -> SseEvent {
    let preview = localized_preview(preview);
    SseEvent::default()
        .event("preview")
        .data(serde_json::to_string(&preview).unwrap_or_else(|_| "{}".to_owned()))
}

async fn latest_head(catalog: &CloudCatalog, owner: &str, chat: Uuid) -> Result<i64, ApiError> {
    let mut db = catalog.db();
    let rows = toasty::sql::query(
        "SELECT COALESCE(MAX(seq), 0) FROM chat_events WHERE owner = ?1 AND chat_id = ?2",
    )
    .bind(owner.to_owned())
    .bind(chat.to_string())
    .exec(&mut db)
    .await
    .map_err(|_| unavailable())?;
    rows.first()
        .map(|row| crate::cloud_catalog::store::int_field(row, 0))
        .transpose()?
        .ok_or_else(unavailable)
}

async fn latest_preview(
    catalog: &CloudCatalog,
    owner: &str,
    chat: Uuid,
) -> Result<Preview, ApiError> {
    let active_preview = active()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .find(|((active_owner, active_chat, _), _)| active_owner == owner && *active_chat == chat)
        .map(|(_, attempt)| attempt.updates.borrow().clone());
    if let Some(preview) = active_preview {
        return Ok(preview);
    }
    let mut db = catalog.db();
    let row = crate::cloud_catalog::orm::ChatPromptAttemptRow::filter(
        crate::cloud_catalog::orm::ChatPromptAttemptRow::fields()
            .owner()
            .eq(owner.to_owned())
            .and(
                crate::cloud_catalog::orm::ChatPromptAttemptRow::fields()
                    .chat_id()
                    .eq(chat.to_string()),
            ),
    )
    .order_by((
        crate::cloud_catalog::orm::ChatPromptAttemptRow::fields()
            .updated_at_ms()
            .desc(),
        crate::cloud_catalog::orm::ChatPromptAttemptRow::fields()
            .request_id()
            .desc(),
    ))
    .first()
    .exec(&mut db)
    .await
    .map_err(|_| unavailable())?;
    let Some(row) = row else {
        return Ok(idle());
    };
    Ok(Preview {
        status: match row.status.as_str() {
            "saved" => "saved",
            "failed" => "failed",
            _ => "unknown",
        },
        request_id: Uuid::parse_str(&row.request_id).ok(),
        turn_id: row.turn_id.and_then(|value| Uuid::parse_str(&value).ok()),
        text: row.text,
        head: row.head,
        error: row.error,
    })
}

fn unavailable() -> ApiError {
    crate::cloud_catalog::store::unavailable()
}
