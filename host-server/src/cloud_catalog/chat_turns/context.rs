use std::collections::BTreeMap;

use acpc_protocol::events::Event;
use axum::http::StatusCode;
use serde_json::Value;
use uuid::Uuid;

use crate::ApiError;
use crate::cloud_catalog::chat_turns::{derived, routing};
use crate::cloud_catalog::orm;
use crate::cloud_catalog::store::CloudCatalog;
use crate::cloud_catalog::strings::{CHAT_NOT_FOUND, REQUESTED_HOSTED_TARGET_UNAVAILABLE};
use crate::hosted_runtime::HostedRuntime;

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
    pub budget_profile_hash: String,
    pub budget: crate::hosted_runtime::ModelBudget,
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
    use crate::cloud_catalog::store::{optional_text, text_field};

    ensure_index(catalog, owner, chat).await?;
    let key = chat.to_string();
    let mut db = catalog.db();
    let mut transaction = crate::cloud_catalog::store::deferred_transaction(&mut db).await?;
    let rows = toasty::sql::query(
        "SELECT COALESCE(p.instructions, ''), c.project_id, cs.active_harness, cs.active_model, pd.default_harness, pd.default_model, cp.effort
         FROM chats c
         LEFT JOIN chat_projects p ON p.owner = c.owner AND p.id = c.project_id
         LEFT JOIN chat_settings cs ON cs.owner = c.owner AND cs.chat_id = c.id
         LEFT JOIN project_defaults pd ON pd.owner = c.owner AND pd.project_id = c.project_id
         LEFT JOIN chat_control_preferences cp ON cp.owner = c.owner AND cp.chat_id = c.id
         WHERE c.owner = ?1 AND c.id = ?2",
    )
    .bind(owner.to_owned())
    .bind(key.clone())
    .exec(&mut transaction)
    .await
    .map_err(|_| unavailable())?;
    let row = rows
        .first()
        .ok_or(ApiError(StatusCode::NOT_FOUND, CHAT_NOT_FOUND))?;
    let instructions = text_field(row, 0)?;
    let project_id = optional_text(row, 1)?;
    let chat_harness = optional_text(row, 2)?;
    let chat_model = optional_text(row, 3)?;
    let project_harness = optional_text(row, 4)?;
    let project_model = optional_text(row, 5)?;
    let effort = optional_text(row, 6)?.filter(|value| !value.trim().is_empty());
    let notes = match project_id {
        Some(project_id) => {
            let rows = orm::ProjectFileRow::filter(
                orm::ProjectFileRow::fields()
                    .owner()
                    .eq(owner.to_owned())
                    .and(orm::ProjectFileRow::fields().project_id().eq(project_id)),
            )
            .order_by((
                orm::ProjectFileRow::fields().created_at_ms().asc(),
                orm::ProjectFileRow::fields().id().asc(),
            ))
            .exec(&mut transaction)
            .await
            .map_err(|_| unavailable())?;
            rows.into_iter()
                .map(|row| (row.name, row.content))
                .collect()
        }
        None => Vec::new(),
    };
    let head = chat_events_head(&mut transaction, owner, &key).await?;
    if head != expected_seq {
        return Err(crate::cloud_catalog::store::stale_cursor());
    }
    let choice = routing::resolve_choice(
        runtime,
        effort,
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
    let budget_profile_hash = derived::budget_profile_hash(budget);
    let summary_row = orm::ChatContextSummaryRow::filter(
        orm::ChatContextSummaryRow::fields()
            .owner()
            .eq(owner.to_owned())
            .and(
                orm::ChatContextSummaryRow::fields()
                    .chat_id()
                    .eq(key.clone()),
            ),
    )
    .first()
    .exec(&mut transaction)
    .await
    .map_err(|_| unavailable())?;
    let stored = match summary_row {
        Some(row)
            if row.summary_version == orm::SUMMARY_VERSION
                && row.content_revision_hash
                    == derived::content_revision_hash(&instructions, &notes, row.covered_seq)
                && budget_compatible(&row, budget, &budget_profile_hash) =>
        {
            Some(derived::SummaryRecord {
                covered_seq: row.covered_seq,
                summary: row.summary,
            })
        }
        _ => None,
    };
    let covered = stored
        .as_ref()
        .map(|summary| summary.covered_seq)
        .unwrap_or(0);
    let index = read_index(&mut transaction, owner, &key).await?;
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
        load_indexed_exchanges(&mut transaction, owner, &key, &selected, head).await?
    };
    transaction.commit().await.map_err(|_| unavailable())?;
    Ok(TurnSnapshot {
        instructions,
        notes,
        choice,
        summary: stored,
        budget_profile_hash,
        budget: budget.clone(),
        exchanges,
    })
}

fn budget_compatible(
    row: &orm::ChatContextSummaryRow,
    current: &crate::hosted_runtime::ModelBudget,
    current_hash: &str,
) -> bool {
    if row.budget_profile_hash == current_hash {
        return true;
    }
    let context_tokens = usize::try_from(row.budget_context_tokens).unwrap_or(0);
    let reserve_tokens = usize::try_from(row.budget_reserve_tokens).unwrap_or(0);
    row.budget_profile_hash == derived::budget_profile_values(context_tokens, reserve_tokens)
        && derived::expanded_budget_compatible(context_tokens, reserve_tokens, current)
}

async fn chat_events_head(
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

async fn read_index(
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
    let mut db = catalog.db();
    let key = chat.to_string();
    let head = chat_events_head(&mut db, owner, &key).await?;
    let index = read_index(&mut db, owner, &key).await?;
    if validate_index(&index, head).is_ok()
        && (index.is_empty() || index_state_matches(&mut db, owner, &key, &index, head).await?)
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

async fn repair_index(
    catalog: &CloudCatalog,
    owner: &str,
    chat: Uuid,
    head: i64,
) -> Result<(), ApiError> {
    let _guard = catalog.writer.lock().await;
    let key = chat.to_string();
    let mut db = catalog.db();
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
    let rows = orm::ChatEventRow::filter(
        orm::ChatEventRow::fields()
            .owner()
            .eq(owner.to_owned())
            .and(orm::ChatEventRow::fields().chat_id().eq(key.clone()))
            .and(orm::ChatEventRow::fields().seq().ge(1))
            .and(orm::ChatEventRow::fields().seq().le(head)),
    )
    .order_by(orm::ChatEventRow::fields().seq().asc())
    .exec(&mut transaction)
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
            .and(orm::ChatTurnBindingRow::fields().chat_id().eq(key.clone()))
            .and(orm::ChatTurnBindingRow::fields().seq().le(head)),
    )
    .order_by(orm::ChatTurnBindingRow::fields().seq().asc())
    .exec(&mut transaction)
    .await
    .map_err(|_| unavailable())?;
    let mut bindings = Vec::new();
    for row in rows {
        bindings.push((row.seq, row.harness, row.model, row.native_session_id));
    }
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

fn unavailable_target() -> ApiError {
    ApiError(StatusCode::CONFLICT, REQUESTED_HOSTED_TARGET_UNAVAILABLE)
}

fn unavailable() -> ApiError {
    crate::cloud_catalog::store::unavailable()
}
