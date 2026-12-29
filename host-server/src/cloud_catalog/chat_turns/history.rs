use acpc_protocol::events::{Event, SessionEvent};
use acpc_protocol::history::HistoryPage;
use axum::http::StatusCode;
use uuid::Uuid;

use crate::ApiError;
use crate::cloud_catalog::orm;
use crate::cloud_catalog::store::CloudCatalog;
use crate::cloud_catalog::strings::CHAT_NOT_FOUND;
use crate::strings::INVALID_HISTORY_CURSOR;

pub(crate) async fn history_page(
    catalog: &CloudCatalog,
    owner: &str,
    chat: Uuid,
    before: Option<i64>,
) -> Result<HistoryPage, ApiError> {
    if before.is_some_and(|before| before < 1) {
        return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_HISTORY_CURSOR));
    }
    crate::cloud_catalog::chat_turns::index::ensure_index(catalog, owner, chat).await?;
    let mut db = catalog.db();
    let key = chat.to_string();
    let rows = toasty::sql::query(
        "SELECT COALESCE((SELECT MAX(seq) FROM chat_events WHERE owner = c.owner AND chat_id = c.id), 0) FROM chats c WHERE c.owner = ?1 AND c.id = ?2",
    )
    .bind(owner.to_owned())
    .bind(key.clone())
    .exec(&mut db)
    .await
    .map_err(|_| unavailable())?;
    let store_head = rows
        .first()
        .map(|row| crate::cloud_catalog::store::int_field(row, 0))
        .transpose()?
        .ok_or(ApiError(StatusCode::NOT_FOUND, CHAT_NOT_FOUND))?;
    let head = before.map_or(store_head, |before| (before - 1).min(store_head));
    let index_rows = orm::ChatTurnIndexRow::filter(
        orm::ChatTurnIndexRow::fields()
            .owner()
            .eq(owner.to_owned())
            .and(orm::ChatTurnIndexRow::fields().chat_id().eq(key.clone()))
            .and(orm::ChatTurnIndexRow::fields().end_seq().le(head)),
    )
    .order_by(orm::ChatTurnIndexRow::fields().end_seq().desc())
    .limit(12)
    .exec(&mut db)
    .await
    .map_err(|_| unavailable())?;
    let starts: Vec<i64> = index_rows.iter().map(|row| row.start_seq).collect();
    let floor = if starts.len() < 12 {
        1
    } else {
        starts.iter().min().copied().unwrap_or(head + 1)
    };
    let events = load_event_window(&mut db, owner, &key, chat, floor, head).await?;
    let state = load_binding_state(&mut db, owner, &key, chat, floor).await?;
    Ok(HistoryPage {
        version: 1,
        logical_session_id: chat,
        head,
        floor,
        before,
        state,
        events,
        joined: false,
    })
}

fn unavailable() -> ApiError {
    crate::cloud_catalog::store::unavailable()
}
async fn load_event_window(
    db: &mut toasty::Db,
    owner: &str,
    key: &str,
    chat: Uuid,
    floor: i64,
    head: i64,
) -> Result<Vec<SessionEvent>, ApiError> {
    let mut events = Vec::new();
    if head >= floor {
        let rows = orm::ChatEventRow::filter(
            orm::ChatEventRow::fields()
                .owner()
                .eq(owner.to_owned())
                .and(orm::ChatEventRow::fields().chat_id().eq(key.to_owned()))
                .and(orm::ChatEventRow::fields().seq().ge(floor))
                .and(orm::ChatEventRow::fields().seq().le(head)),
        )
        .order_by(orm::ChatEventRow::fields().seq().asc())
        .exec(&mut *db)
        .await
        .map_err(|_| unavailable())?;
        for row in rows {
            events.push(SessionEvent {
                logical_session_id: chat,
                seq: row.seq,
                event: serde_json::from_str(&row.payload).map_err(|_| unavailable())?,
            });
        }
        if events.len() != usize::try_from(head - floor + 1).unwrap_or(0)
            || events.first().is_some_and(|event| event.seq != floor)
            || events.last().is_some_and(|event| event.seq != head)
        {
            return Err(unavailable());
        }
    }
    Ok(events)
}

async fn load_binding_state(
    db: &mut toasty::Db,
    owner: &str,
    key: &str,
    chat: Uuid,
    floor: i64,
) -> Result<Vec<SessionEvent>, ApiError> {
    let mut state = Vec::new();
    let binding = orm::ChatTurnBindingRow::filter(
        orm::ChatTurnBindingRow::fields()
            .owner()
            .eq(owner.to_owned())
            .and(
                orm::ChatTurnBindingRow::fields()
                    .chat_id()
                    .eq(key.to_owned()),
            )
            .and(orm::ChatTurnBindingRow::fields().seq().lt(floor)),
    )
    .order_by(orm::ChatTurnBindingRow::fields().seq().desc())
    .first()
    .exec(&mut *db)
    .await
    .map_err(|_| unavailable())?;
    if let Some(row) = binding {
        state.push(SessionEvent {
            logical_session_id: chat,
            seq: row.seq,
            event: Event::HarnessBound {
                harness_id: row.harness,
                native_session_id: row.native_session_id,
                cwd: None,
                model_id: None,
                context_owed: None,
            },
        });
    }
    Ok(state)
}
