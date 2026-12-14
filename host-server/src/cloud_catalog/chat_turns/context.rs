use std::collections::BTreeMap;

use acpc_protocol::events::Event;
use axum::http::StatusCode;
use serde_json::Value;
use uuid::Uuid;

use crate::ApiError;
use crate::cloud_catalog::chat_turns::{derived, routing};
use crate::cloud_catalog::store::CloudCatalog;
use crate::hosted_runtime::HostedRuntime;

pub(crate) const SUMMARY_VERSION: i64 = 2;

#[derive(Clone, Debug)]
pub(crate) struct Exchange {
    pub start_seq: i64,
    pub end_seq: i64,
    pub user: String,
    pub answer: String,
}

#[derive(Clone)]
pub(crate) struct TurnSnapshot {
    pub instructions: String,
    pub notes: Vec<(String, String)>,
    pub choice: routing::EffectiveTarget,
    pub summary: Option<derived::SummaryRecord>,
    pub revision: String,
    pub exchanges: Vec<Exchange>,
}

#[derive(Clone)]
struct IndexRow {
    turn_id: String,
    start_seq: i64,
    end_seq: i64,
    answer_seq: i64,
    harness: Option<String>,
    model: Option<String>,
    native_session_id: Option<String>,
    index_version: i64,
}

pub(crate) async fn turn_snapshot(
    catalog: &CloudCatalog,
    runtime: &HostedRuntime,
    owner: &str,
    chat: Uuid,
    expected_seq: i64,
) -> Result<TurnSnapshot, ApiError> {
    ensure_index(catalog, owner, chat).await?;
    let key = chat.to_string();
    let mut connection = catalog.connection().await.map_err(|_| unavailable())?;
    connection.set_transaction_behavior(turso::transaction::TransactionBehavior::Deferred);
    let transaction = connection.transaction().await.map_err(|_| unavailable())?;
    let mut rows = transaction
        .query(
            "SELECT COALESCE(p.instructions, ''), c.project_id, cs.active_harness, cs.active_model, pd.default_harness, pd.default_model
             FROM chats c
             LEFT JOIN chat_projects p ON p.owner = c.owner AND p.id = c.project_id
             LEFT JOIN chat_settings cs ON cs.owner = c.owner AND cs.chat_id = c.id
             LEFT JOIN project_defaults pd ON pd.owner = c.owner AND pd.project_id = c.project_id
             WHERE c.owner = ?1 AND c.id = ?2",
            turso::params![owner.to_owned(), key.clone()],
        )
        .await
        .map_err(|_| unavailable())?;
    let row = rows
        .next()
        .await
        .map_err(|_| unavailable())?
        .ok_or(ApiError(StatusCode::NOT_FOUND, "cloud chat not found"))?;
    let instructions: String = row.get(0).map_err(|_| unavailable())?;
    let project_id = crate::cloud_catalog::store::optional_text(&row, 1)?;
    let chat_harness = crate::cloud_catalog::store::optional_text(&row, 2)?;
    let chat_model = crate::cloud_catalog::store::optional_text(&row, 3)?;
    let project_harness = crate::cloud_catalog::store::optional_text(&row, 4)?;
    let project_model = crate::cloud_catalog::store::optional_text(&row, 5)?;
    drop(rows);
    let notes = match project_id {
        Some(project_id) => {
            let mut rows = transaction
                .query(
                    "SELECT name, content FROM project_files WHERE owner = ?1 AND project_id = ?2 ORDER BY created_at_ms ASC, id ASC",
                    turso::params![owner.to_owned(), project_id],
                )
                .await
                .map_err(|_| unavailable())?;
            let mut notes = Vec::new();
            while let Some(row) = rows.next().await.map_err(|_| unavailable())? {
                notes.push((
                    row.get(0).map_err(|_| unavailable())?,
                    row.get(1).map_err(|_| unavailable())?,
                ));
            }
            notes
        }
        None => Vec::new(),
    };
    let mut rows = transaction
        .query(
            "SELECT COALESCE(MAX(seq), 0) FROM chat_events WHERE owner = ?1 AND chat_id = ?2",
            turso::params![owner.to_owned(), key.clone()],
        )
        .await
        .map_err(|_| unavailable())?;
    let head: i64 = rows
        .next()
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(unavailable)?
        .get(0)
        .map_err(|_| unavailable())?;
    drop(rows);
    if head != expected_seq {
        return Err(crate::cloud_catalog::store::stale_cursor());
    }
    let choice = resolve_choice(
        runtime,
        chat_harness,
        chat_model,
        project_harness,
        project_model,
    )?;
    let (_, target) = runtime
        .target(Some(&choice.harness))
        .map_err(|_| unavailable_target())?;
    let budget = target
        .models
        .get(&choice.model)
        .ok_or_else(unavailable_target)?;
    let revision = derived::revision_hash(
        &instructions,
        &notes,
        &choice.harness,
        &choice.model,
        target,
        budget,
    );
    let mut rows = transaction
        .query(
            "SELECT covered_seq, summary, revision_hash, harness, model, summary_version FROM chat_context_summaries WHERE owner = ?1 AND chat_id = ?2",
            turso::params![owner.to_owned(), key.clone()],
        )
        .await
        .map_err(|_| unavailable())?;
    let stored = match rows.next().await.map_err(|_| unavailable())? {
        Some(row) => {
            let stored_revision: String = row.get(2).map_err(|_| unavailable())?;
            let stored_harness: String = row.get(3).map_err(|_| unavailable())?;
            let stored_model: String = row.get(4).map_err(|_| unavailable())?;
            let version: i64 = row.get(5).map_err(|_| unavailable())?;
            if version == SUMMARY_VERSION
                && stored_revision == revision
                && stored_harness == choice.harness
                && stored_model == choice.model
            {
                Some(derived::SummaryRecord {
                    covered_seq: row.get(0).map_err(|_| unavailable())?,
                    summary: row.get(1).map_err(|_| unavailable())?,
                })
            } else {
                None
            }
        }
        None => None,
    };
    drop(rows);
    let covered = stored
        .as_ref()
        .map(|summary| summary.covered_seq)
        .unwrap_or(0);
    let index = read_index(&transaction, owner, &key).await?;
    validate_index(&index, head)?;
    let boundary_valid = covered == 0 || index.iter().any(|row| row.end_seq == covered);
    if !boundary_valid {
        return Err(unavailable());
    }
    let selected: Vec<_> = index
        .into_iter()
        .filter(|row| row.end_seq > covered)
        .collect();
    let exchanges = if selected.is_empty() {
        Vec::new()
    } else {
        load_indexed_exchanges(&transaction, owner, &key, &selected, head).await?
    };
    transaction.commit().await.map_err(|_| unavailable())?;
    Ok(TurnSnapshot {
        instructions,
        notes,
        choice,
        summary: stored,
        revision,
        exchanges,
    })
}

fn resolve_choice(
    runtime: &HostedRuntime,
    chat_harness: Option<String>,
    chat_model: Option<String>,
    project_harness: Option<String>,
    project_model: Option<String>,
) -> Result<routing::EffectiveTarget, ApiError> {
    let (harness, model, source) = if let Some(harness) = chat_harness {
        (harness, chat_model, "chat")
    } else if project_harness.is_some() || project_model.is_some() {
        let host = runtime
            .target(None)
            .map_err(|_| unavailable_target())?
            .0
            .to_owned();
        (project_harness.unwrap_or(host), project_model, "project")
    } else {
        let host = runtime
            .target(None)
            .map_err(|_| unavailable_target())?
            .0
            .to_owned();
        (host, None, "host")
    };
    let (_, target) = runtime
        .target(Some(&harness))
        .map_err(|_| unavailable_target())?;
    let model = match model {
        Some(model) if target.models.contains_key(&model) => model,
        Some(_) => return Err(unavailable_target()),
        None => target.default_model.clone(),
    };
    Ok(routing::EffectiveTarget {
        harness,
        model,
        source,
    })
}

async fn read_index(
    connection: &turso::transaction::Transaction<'_>,
    owner: &str,
    key: &str,
) -> Result<Vec<IndexRow>, ApiError> {
    let mut rows = connection
        .query(
            "SELECT turn_id, start_seq, end_seq, answer_seq, harness, model, native_session_id, index_version FROM chat_turn_index WHERE owner = ?1 AND chat_id = ?2 ORDER BY start_seq ASC",
            turso::params![owner.to_owned(), key.to_owned()],
        )
        .await
        .map_err(|_| unavailable())?;
    let mut index = Vec::new();
    while let Some(row) = rows.next().await.map_err(|_| unavailable())? {
        index.push(IndexRow {
            turn_id: row.get(0).map_err(|_| unavailable())?,
            start_seq: row.get(1).map_err(|_| unavailable())?,
            end_seq: row.get(2).map_err(|_| unavailable())?,
            answer_seq: row.get(3).map_err(|_| unavailable())?,
            harness: crate::cloud_catalog::store::optional_text(&row, 4)?,
            model: crate::cloud_catalog::store::optional_text(&row, 5)?,
            native_session_id: crate::cloud_catalog::store::optional_text(&row, 6)?,
            index_version: row.get(7).map_err(|_| unavailable())?,
        });
    }
    Ok(index)
}

fn validate_index(index: &[IndexRow], head: i64) -> Result<(), ApiError> {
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
        if position != 0 && index[position - 1].end_seq + 1 != row.start_seq {
            return Err(unavailable());
        }
    }
    Ok(())
}

async fn load_indexed_exchanges(
    connection: &turso::transaction::Transaction<'_>,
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
        let start = indexed_event(connection, owner, key, row.start_seq).await?;
        let end = indexed_event(connection, owner, key, row.end_seq).await?;
        let answer = indexed_event(connection, owner, key, row.answer_seq).await?;
        let user = match start {
            Event::PromptSubmitted { text, .. } => text,
            _ => return Err(unavailable()),
        };
        if !matches!(end, Event::PromptFinished { .. }) {
            return Err(unavailable());
        }
        let answer = match answer {
            Event::AgentUpdate { update } if is_agent_message(&update) => update
                .pointer("/content/text")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            _ => return Err(unavailable()),
        };
        exchanges.push(Exchange {
            start_seq: row.start_seq,
            end_seq: row.end_seq,
            user,
            answer,
        });
    }
    Ok(exchanges)
}

async fn indexed_event(
    connection: &turso::transaction::Transaction<'_>,
    owner: &str,
    key: &str,
    seq: i64,
) -> Result<Event, ApiError> {
    let mut rows = connection
        .query(
            "SELECT payload FROM chat_events WHERE owner = ?1 AND chat_id = ?2 AND seq = ?3",
            turso::params![owner.to_owned(), key.to_owned(), seq],
        )
        .await
        .map_err(|_| unavailable())?;
    let row = rows
        .next()
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(unavailable)?;
    let payload: String = row.get(0).map_err(|_| unavailable())?;
    serde_json::from_str(&payload).map_err(|_| unavailable())
}

fn is_agent_message(update: &Value) -> bool {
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
    let connection = catalog.connection().await.map_err(|_| unavailable())?;
    let key = chat.to_string();
    let mut rows = connection
        .query(
            "SELECT COALESCE(MAX(seq), 0) FROM chat_events WHERE owner = ?1 AND chat_id = ?2",
            turso::params![owner.to_owned(), key.clone()],
        )
        .await
        .map_err(|_| unavailable())?;
    let head: i64 = rows
        .next()
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(unavailable)?
        .get(0)
        .map_err(|_| unavailable())?;
    drop(rows);
    let mut rows = connection
        .query(
            "SELECT turn_id, start_seq, end_seq, answer_seq, harness, model, native_session_id, index_version FROM chat_turn_index WHERE owner = ?1 AND chat_id = ?2 ORDER BY start_seq ASC",
            turso::params![owner.to_owned(), key.clone()],
        )
        .await
        .map_err(|_| unavailable())?;
    let mut index = Vec::new();
    while let Some(row) = rows.next().await.map_err(|_| unavailable())? {
        index.push(IndexRow {
            turn_id: row.get(0).map_err(|_| unavailable())?,
            start_seq: row.get(1).map_err(|_| unavailable())?,
            end_seq: row.get(2).map_err(|_| unavailable())?,
            answer_seq: row.get(3).map_err(|_| unavailable())?,
            harness: crate::cloud_catalog::store::optional_text(&row, 4)?,
            model: crate::cloud_catalog::store::optional_text(&row, 5)?,
            native_session_id: crate::cloud_catalog::store::optional_text(&row, 6)?,
            index_version: row.get(7).map_err(|_| unavailable())?,
        });
    }
    drop(rows);
    if validate_index(&index, head).is_ok()
        && (index.is_empty() || index_state_matches(&connection, owner, &key, &index, head).await?)
    {
        return Ok(());
    }
    repair_index(catalog, owner, chat, head).await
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
    connection: &turso::Connection,
    owner: &str,
    key: &str,
    index: &[IndexRow],
    head: i64,
) -> Result<bool, ApiError> {
    let mut rows = connection
        .query(
            "SELECT head, index_hash, index_version FROM chat_turn_index_state WHERE owner = ?1 AND chat_id = ?2",
            turso::params![owner.to_owned(), key.to_owned()],
        )
        .await
        .map_err(|_| unavailable())?;
    let Some(row) = rows.next().await.map_err(|_| unavailable())? else {
        return Ok(false);
    };
    let stored_head: i64 = row.get(0).map_err(|_| unavailable())?;
    let stored_hash: String = row.get(1).map_err(|_| unavailable())?;
    let version: i64 = row.get(2).map_err(|_| unavailable())?;
    Ok(stored_head == head && version == 2 && stored_hash == index_hash(index))
}

async fn repair_index(
    catalog: &CloudCatalog,
    owner: &str,
    chat: Uuid,
    head: i64,
) -> Result<(), ApiError> {
    let _guard = catalog.writer.lock().await;
    let key = chat.to_string();
    let mut connection = catalog.connection().await.map_err(|_| unavailable())?;
    connection.set_transaction_behavior(turso::transaction::TransactionBehavior::Immediate);
    let transaction = connection.transaction().await.map_err(|_| unavailable())?;
    let mut rows = transaction
        .query(
            "SELECT COALESCE(MAX(seq), 0) FROM chat_events WHERE owner = ?1 AND chat_id = ?2",
            turso::params![owner.to_owned(), key.clone()],
        )
        .await
        .map_err(|_| unavailable())?;
    let current_head: i64 = rows
        .next()
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(unavailable)?
        .get(0)
        .map_err(|_| unavailable())?;
    drop(rows);
    if current_head != head {
        return Err(crate::cloud_catalog::store::stale_cursor());
    }
    transaction
        .execute(
            "DELETE FROM chat_turn_index WHERE owner = ?1 AND chat_id = ?2",
            turso::params![owner.to_owned(), key.clone()],
        )
        .await
        .map_err(|_| unavailable())?;
    if head == 0 {
        transaction
            .execute(
                "INSERT INTO chat_turn_index_state (owner, chat_id, head, index_hash, index_version) VALUES (?1, ?2, 0, '', 2) ON CONFLICT(owner, chat_id) DO UPDATE SET head = 0, index_hash = '', index_version = 2",
                turso::params![owner.to_owned(), key.clone()],
            )
            .await
            .map_err(|_| unavailable())?;
        transaction.commit().await.map_err(|_| unavailable())?;
        return Ok(());
    }
    let mut rows = transaction
        .query(
            "SELECT seq, payload FROM chat_events WHERE owner = ?1 AND chat_id = ?2 AND seq >= 1 AND seq <= ?3 ORDER BY seq",
            turso::params![owner.to_owned(), key.clone(), head],
        )
        .await
        .map_err(|_| unavailable())?;
    let mut events = BTreeMap::new();
    while let Some(row) = rows.next().await.map_err(|_| unavailable())? {
        let payload: String = row.get(1).map_err(|_| unavailable())?;
        events.insert(
            row.get::<i64>(0).map_err(|_| unavailable())?,
            serde_json::from_str::<Event>(&payload).map_err(|_| unavailable())?,
        );
    }
    drop(rows);
    if events.len() != usize::try_from(head).unwrap_or(0) {
        return Err(unavailable());
    }
    let mut rows = transaction
        .query(
            "SELECT seq, harness, model, native_session_id FROM chat_turn_bindings WHERE owner = ?1 AND chat_id = ?2 AND seq <= ?3 ORDER BY seq ASC",
            turso::params![owner.to_owned(), key.clone(), head],
        )
        .await
        .map_err(|_| unavailable())?;
    let mut bindings = Vec::new();
    while let Some(row) = rows.next().await.map_err(|_| unavailable())? {
        bindings.push((
            row.get::<i64>(0).map_err(|_| unavailable())?,
            row.get::<String>(1).map_err(|_| unavailable())?,
            row.get::<String>(2).map_err(|_| unavailable())?,
            row.get::<String>(3).map_err(|_| unavailable())?,
        ));
    }
    drop(rows);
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
        if !matches!(events.get(&end), Some(Event::PromptFinished { .. })) {
            return Err(unavailable());
        }
        let (turn_id, answer_seq) = match events.get(&start) {
            Some(Event::PromptSubmitted { turn_id, .. }) => {
                let turn_id = turn_id.ok_or_else(unavailable)?;
                let answer = (start..=end)
                    .rev()
                    .find(|seq| {
                        matches!(events.get(seq), Some(Event::AgentUpdate { update }) if is_agent_message(update))
                    })
                    .ok_or_else(unavailable)?;
                (turn_id, answer)
            }
            _ => return Err(unavailable()),
        };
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
        transaction
            .execute(
                "INSERT INTO chat_turn_index (owner, chat_id, turn_id, start_seq, end_seq, answer_seq, harness, model, native_session_id, index_version) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 2)",
                turso::params![
                    owner.to_owned(),
                    key.clone(),
                    turn_id.to_string(),
                    start,
                    end,
                    answer_seq,
                    harness.clone(),
                    model.clone(),
                    native.clone()
                ],
            )
            .await
            .map_err(|_| unavailable())?;
    }
    transaction
        .execute(
            "INSERT INTO chat_turn_index_state (owner, chat_id, head, index_hash, index_version) VALUES (?1, ?2, ?3, ?4, 2) ON CONFLICT(owner, chat_id) DO UPDATE SET head = excluded.head, index_hash = excluded.index_hash, index_version = excluded.index_version",
            turso::params![owner.to_owned(), key.clone(), head, index_hash],
        )
        .await
        .map_err(|_| unavailable())?;
    transaction.commit().await.map_err(|_| unavailable())?;
    Ok(())
}

fn unavailable_target() -> ApiError {
    ApiError(
        StatusCode::CONFLICT,
        "requested hosted target is unavailable",
    )
}

fn unavailable() -> ApiError {
    crate::cloud_catalog::store::unavailable()
}
