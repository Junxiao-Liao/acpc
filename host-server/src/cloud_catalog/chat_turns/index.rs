use std::collections::BTreeMap;

use acpc_protocol::events::Event;
use serde_json::Value;
use uuid::Uuid;

use crate::ApiError;
use crate::cloud_catalog::chat_turns::context::Exchange;
use crate::cloud_catalog::chat_turns::derived;
use crate::cloud_catalog::orm;
use crate::cloud_catalog::store::writer::{CatalogWrite, CatalogWriter, TurnWrite};
use crate::cloud_catalog::store::{CloudCatalog, unavailable};

pub(crate) struct IndexRow {
    pub turn_id: String,
    pub start_seq: i64,
    pub end_seq: i64,
    pub answer_seq: i64,
    pub harness: Option<String>,
    pub model: Option<String>,
    pub native_session_id: Option<String>,
    pub index_version: i64,
}

pub(crate) async fn chat_events_head(
    executor: &mut dyn toasty::Executor,
    owner: &str,
    key: &str,
) -> Result<i64, ApiError> {
    let rows = toasty::sql::query(
        "SELECT COALESCE(MAX(seq), 0) FROM chat_events WHERE owner = ?1 AND chat_id = ?2",
    )
    .bind(owner.to_owned())
    .bind(key.to_owned())
    .exec(executor)
    .await
    .map_err(|_| unavailable())?;
    rows.first()
        .map(|row| crate::cloud_catalog::store::int_field(row, 0))
        .transpose()?
        .ok_or_else(unavailable)
}

pub(crate) async fn read_index(
    executor: &mut dyn toasty::Executor,
    owner: &str,
    key: &str,
) -> Result<Vec<IndexRow>, ApiError> {
    let rows = orm::ChatTurnIndexRow::filter(
        orm::ChatTurnIndexRow::fields()
            .owner()
            .eq(owner.to_owned())
            .and(orm::ChatTurnIndexRow::fields().chat_id().eq(key.to_owned())),
    )
    .order_by(orm::ChatTurnIndexRow::fields().start_seq().asc())
    .exec(executor)
    .await
    .map_err(|_| unavailable())?;
    let mut index = Vec::new();
    for row in rows {
        index.push(IndexRow {
            turn_id: row.turn_id,
            start_seq: row.start_seq,
            end_seq: row.end_seq,
            answer_seq: row.answer_seq,
            harness: row.harness,
            model: row.model,
            native_session_id: row.native_session_id,
            index_version: row.index_version,
        });
    }
    Ok(index)
}

pub(crate) fn validate_index(index: &[IndexRow], head: i64) -> Result<(), ApiError> {
    if head == 0 {
        return if index.is_empty() {
            Ok(())
        } else {
            Err(unavailable())
        };
    }
    if index.first().is_none_or(|row| row.start_seq != 1)
        || index.last().is_none_or(|row| row.end_seq != head)
    {
        return Err(unavailable());
    }
    for (position, row) in index.iter().enumerate() {
        if row.index_version != 2 || row.start_seq > row.answer_seq || row.answer_seq > row.end_seq
        {
            return Err(unavailable());
        }
        if position != 0
            && index
                .get(position - 1)
                .is_none_or(|prev| prev.end_seq + 1 != row.start_seq)
        {
            return Err(unavailable());
        }
    }
    Ok(())
}

pub(crate) async fn load_indexed_exchanges(
    executor: &mut dyn toasty::Executor,
    owner: &str,
    key: &str,
    index: &[IndexRow],
    head: i64,
) -> Result<Vec<Exchange>, ApiError> {
    let mut exchanges = Vec::new();
    for row in index {
        if row.end_seq > head {
            return Err(unavailable());
        }
        let start = indexed_event(executor, owner, key, row.start_seq).await?;
        let end = indexed_event(executor, owner, key, row.end_seq).await?;
        let answer = indexed_event(executor, owner, key, row.answer_seq).await?;
        let Event::PromptSubmitted { text: user, .. } = start else {
            return Err(unavailable());
        };
        if !is_end_of_turn(&end) {
            return Err(unavailable());
        }
        let is_complete = matches!(end, Event::PromptFinished { .. });
        let answer = match answer {
            Event::AgentUpdate { update } if is_agent_message(&update) => update
                .pointer("/content/text")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            _ if !is_complete => String::new(),
            _ => return Err(unavailable()),
        };
        exchanges.push(Exchange {
            start_seq: row.start_seq,
            end_seq: row.end_seq,
            user,
            answer,
            is_complete,
        });
    }
    Ok(exchanges)
}

async fn indexed_event(
    executor: &mut dyn toasty::Executor,
    owner: &str,
    key: &str,
    seq: i64,
) -> Result<Event, ApiError> {
    let row = orm::ChatEventRow::filter(
        orm::ChatEventRow::fields()
            .owner()
            .eq(owner.to_owned())
            .and(orm::ChatEventRow::fields().chat_id().eq(key.to_owned()))
            .and(orm::ChatEventRow::fields().seq().eq(seq)),
    )
    .first()
    .exec(executor)
    .await
    .map_err(|_| unavailable())?
    .ok_or_else(unavailable)?;
    serde_json::from_str(&row.payload).map_err(|_| unavailable())
}

fn is_end_of_turn(event: &Event) -> bool {
    matches!(
        event,
        Event::PromptFinished { .. } | Event::PromptFailed { .. } | Event::PromptCancelled { .. }
    )
}

pub(crate) fn is_agent_message(update: &Value) -> bool {
    matches!(
        update.get("sessionUpdate").and_then(Value::as_str),
        Some("agent_message" | "agent_message_chunk")
    )
}

pub(crate) async fn ensure_index(
    catalog: &CloudCatalog,
    owner: &str,
    chat: Uuid,
) -> Result<(), ApiError> {
    let mut db = catalog.db();
    let key = chat.to_string();
    let head = chat_events_head(&mut db, owner, &key).await?;
    let index = read_index(&mut db, owner, &key).await?;
    if validate_index(&index, head).is_ok()
        && (index.is_empty() || index_state_matches(&mut db, owner, &key, &index, head).await?)
    {
        return Ok(());
    }
    let owner = owner.to_owned();
    catalog
        .write(|reply| {
            CatalogWrite::Turn(TurnWrite::RepairIndex {
                owner,
                chat,
                head,
                reply,
            })
        })
        .await
}

fn index_hash(index: &[IndexRow]) -> String {
    let mut hash = String::new();
    for row in index {
        hash = derived::index_row_hash(
            &hash,
            &row.turn_id,
            (row.start_seq, row.end_seq, row.answer_seq),
            row.harness.as_deref(),
            row.model.as_deref(),
            row.native_session_id.as_deref(),
        );
    }
    hash
}

async fn index_state_matches(
    executor: &mut dyn toasty::Executor,
    owner: &str,
    key: &str,
    index: &[IndexRow],
    head: i64,
) -> Result<bool, ApiError> {
    let row = orm::ChatTurnIndexStateRow::filter(
        orm::ChatTurnIndexStateRow::fields()
            .owner()
            .eq(owner.to_owned())
            .and(
                orm::ChatTurnIndexStateRow::fields()
                    .chat_id()
                    .eq(key.to_owned()),
            ),
    )
    .first()
    .exec(executor)
    .await
    .map_err(|_| unavailable())?;
    let Some(row) = row else {
        return Ok(false);
    };
    Ok(row.head == head && row.index_version == 2 && row.index_hash == index_hash(index))
}

pub(crate) async fn repair_index(
    writer: &CatalogWriter,
    owner: &str,
    chat: Uuid,
    head: i64,
) -> Result<(), ApiError> {
    let key = chat.to_string();
    let mut db = writer.db();
    let mut transaction = crate::cloud_catalog::store::immediate_transaction(&mut db).await?;
    let current_head = chat_events_head(&mut transaction, owner, &key).await?;
    if current_head != head {
        return Err(crate::cloud_catalog::store::stale_cursor());
    }
    orm::ChatTurnIndexRow::filter(
        orm::ChatTurnIndexRow::fields()
            .owner()
            .eq(owner.to_owned())
            .and(orm::ChatTurnIndexRow::fields().chat_id().eq(key.clone())),
    )
    .delete()
    .exec(&mut transaction)
    .await
    .map_err(|_| unavailable())?;
    if head == 0 {
        orm::ChatTurnIndexStateRow::upsert_by_owner_and_chat_id(owner.to_owned(), key.clone())
            .head(0)
            .index_hash(String::new())
            .index_version(2)
            .exec(&mut transaction)
            .await
            .map_err(|_| unavailable())?;
        transaction.commit().await.map_err(|_| unavailable())?;
        return Ok(());
    }
    let (events, bindings) = load_repair_inputs(&mut transaction, owner, &key, head).await?;
    let starts: Vec<i64> = events
        .iter()
        .filter_map(|(seq, event)| matches!(event, Event::PromptSubmitted { .. }).then_some(*seq))
        .collect();
    if starts.first().copied() != Some(1) {
        return Err(unavailable());
    }
    let mut index_hash = String::new();
    for (position, start) in starts.iter().copied().enumerate() {
        let end = match starts.get(position + 1) {
            Some(next) => next - 1,
            None => head,
        };
        if !events.get(&end).is_some_and(is_end_of_turn) {
            return Err(unavailable());
        }
        let (turn_id, answer_seq) = repair_turn_identity(&events, start, end)?;
        let binding = bindings.iter().find(|(seq, _, _, _)| *seq == start);
        let (harness, model, native) = match binding {
            Some((_, harness, model, native)) => (
                Some(harness.clone()),
                Some(model.clone()),
                Some(native.clone()),
            ),
            None => (None, None, None),
        };
        index_hash = derived::index_row_hash(
            &index_hash,
            &turn_id.to_string(),
            (start, end, answer_seq),
            harness.as_deref(),
            model.as_deref(),
            native.as_deref(),
        );
        orm::ChatTurnIndexRow::create()
            .owner(owner.to_owned())
            .chat_id(key.clone())
            .turn_id(turn_id.to_string())
            .start_seq(start)
            .end_seq(end)
            .answer_seq(answer_seq)
            .harness(harness)
            .model(model)
            .native_session_id(native)
            .index_version(2)
            .exec(&mut transaction)
            .await
            .map_err(|_| unavailable())?;
    }
    orm::ChatTurnIndexStateRow::upsert_by_owner_and_chat_id(owner.to_owned(), key.clone())
        .head(head)
        .index_hash(index_hash)
        .index_version(2)
        .exec(&mut transaction)
        .await
        .map_err(|_| unavailable())?;
    transaction.commit().await.map_err(|_| unavailable())?;
    Ok(())
}
async fn load_repair_inputs(
    transaction: &mut toasty::Transaction<'_>,
    owner: &str,
    key: &str,
    head: i64,
) -> Result<(BTreeMap<i64, Event>, Vec<(i64, String, String, String)>), ApiError> {
    let rows = orm::ChatEventRow::filter(
        orm::ChatEventRow::fields()
            .owner()
            .eq(owner.to_owned())
            .and(orm::ChatEventRow::fields().chat_id().eq(key.to_owned()))
            .and(orm::ChatEventRow::fields().seq().ge(1))
            .and(orm::ChatEventRow::fields().seq().le(head)),
    )
    .order_by(orm::ChatEventRow::fields().seq().asc())
    .exec(&mut *transaction)
    .await
    .map_err(|_| unavailable())?;
    let mut events = BTreeMap::new();
    for row in rows {
        events.insert(
            row.seq,
            serde_json::from_str::<Event>(&row.payload).map_err(|_| unavailable())?,
        );
    }
    if events.len() != usize::try_from(head).unwrap_or(0) {
        return Err(unavailable());
    }
    let rows = orm::ChatTurnBindingRow::filter(
        orm::ChatTurnBindingRow::fields()
            .owner()
            .eq(owner.to_owned())
            .and(
                orm::ChatTurnBindingRow::fields()
                    .chat_id()
                    .eq(key.to_owned()),
            )
            .and(orm::ChatTurnBindingRow::fields().seq().le(head)),
    )
    .order_by(orm::ChatTurnBindingRow::fields().seq().asc())
    .exec(&mut *transaction)
    .await
    .map_err(|_| unavailable())?;
    let mut bindings = Vec::new();
    for row in rows {
        bindings.push((row.seq, row.harness, row.model, row.native_session_id));
    }
    Ok((events, bindings))
}

fn repair_turn_identity(
    events: &BTreeMap<i64, Event>,
    start: i64,
    end: i64,
) -> Result<(Uuid, i64), ApiError> {
    match events.get(&start) {
        Some(Event::PromptSubmitted { turn_id, .. }) => {
            let turn_id = turn_id.ok_or_else(unavailable)?;
            let answer = (start..=end)
                .rev()
                .find(|seq| {
                    matches!(events.get(seq), Some(Event::AgentUpdate { update }) if is_agent_message(update))
                });
            match (answer, events.get(&end)) {
                (Some(answer), _) => Ok((turn_id, answer)),
                (None, Some(Event::PromptFinished { .. })) => Err(unavailable()),
                (None, _) => Ok((turn_id, end)),
            }
        }
        _ => Err(unavailable()),
    }
}
