use acpc_protocol::events::{Event, SessionEvent};
use acpc_protocol::history::HistoryPage;
use axum::http::StatusCode;
use uuid::Uuid;

use crate::ApiError;
use crate::cloud_catalog::chat_turns::context;
use crate::cloud_catalog::store::CloudCatalog;

pub(crate) async fn history_page(
    catalog: &CloudCatalog,
    owner: &str,
    chat: Uuid,
    before: Option<i64>,
) -> Result<HistoryPage, ApiError> {
    if before.is_some_and(|before| before < 1) {
        return Err(ApiError(StatusCode::BAD_REQUEST, "invalid history cursor"));
    }
    context::ensure_index(catalog, owner, chat).await?;
    let connection = catalog.connection().await.map_err(|_| unavailable())?;
    let key = chat.to_string();
    let mut rows = connection
        .query(
            "SELECT COALESCE((SELECT MAX(seq) FROM chat_events WHERE owner = c.owner AND chat_id = c.id), 0) FROM chats c WHERE c.owner = ?1 AND c.id = ?2",
            turso::params![owner.to_owned(), key.clone()],
        )
        .await
        .map_err(|_| unavailable())?;
    let store_head: i64 = rows
        .next()
        .await
        .map_err(|_| unavailable())?
        .ok_or(ApiError(StatusCode::NOT_FOUND, "cloud chat not found"))?
        .get(0)
        .map_err(|_| unavailable())?;
    drop(rows);
    let head = before.map_or(store_head, |before| (before - 1).min(store_head));
    let mut rows = connection
        .query(
            "SELECT start_seq FROM chat_turn_index WHERE owner = ?1 AND chat_id = ?2 AND end_seq <= ?3 ORDER BY end_seq DESC LIMIT 12",
            turso::params![owner.to_owned(), key.clone(), head],
        )
        .await
        .map_err(|_| unavailable())?;
    let mut starts = Vec::new();
    while let Some(row) = rows.next().await.map_err(|_| unavailable())? {
        starts.push(row.get::<i64>(0).map_err(|_| unavailable())?);
    }
    drop(rows);
    let floor = if starts.len() < 12 {
        1
    } else {
        starts.iter().min().copied().unwrap_or(head + 1)
    };
    let mut events = Vec::new();
    if head >= floor {
        let mut rows = connection
            .query(
                "SELECT seq, payload FROM chat_events WHERE owner = ?1 AND chat_id = ?2 AND seq >= ?3 AND seq <= ?4 ORDER BY seq",
                turso::params![owner.to_owned(), key.clone(), floor, head],
            )
            .await
            .map_err(|_| unavailable())?;
        while let Some(row) = rows.next().await.map_err(|_| unavailable())? {
            let payload: String = row.get(1).map_err(|_| unavailable())?;
            events.push(SessionEvent {
                logical_session_id: chat,
                seq: row.get(0).map_err(|_| unavailable())?,
                event: serde_json::from_str(&payload).map_err(|_| unavailable())?,
            });
        }
        if events.len() != usize::try_from(head - floor + 1).unwrap_or(0)
            || events.first().is_some_and(|event| event.seq != floor)
            || events.last().is_some_and(|event| event.seq != head)
        {
            return Err(unavailable());
        }
    }
    let mut state = Vec::new();
    let mut rows = connection
        .query(
            "SELECT seq, harness, native_session_id FROM chat_turn_bindings WHERE owner = ?1 AND chat_id = ?2 AND seq < ?3 ORDER BY seq DESC LIMIT 1",
            turso::params![owner.to_owned(), key, floor],
        )
        .await
        .map_err(|_| unavailable())?;
    if let Some(row) = rows.next().await.map_err(|_| unavailable())? {
        state.push(SessionEvent {
            logical_session_id: chat,
            seq: row.get(0).map_err(|_| unavailable())?,
            event: Event::HarnessBound {
                harness_id: row.get(1).map_err(|_| unavailable())?,
                native_session_id: row.get(2).map_err(|_| unavailable())?,
                cwd: None,
                model_id: None,
            },
        });
    }
    Ok(HistoryPage {
        version: 1,
        logical_session_id: chat,
        head,
        floor,
        before,
        state,
        events,
    })
}

fn unavailable() -> ApiError {
    crate::cloud_catalog::store::unavailable()
}
