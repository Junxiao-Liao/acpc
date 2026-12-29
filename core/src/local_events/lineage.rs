use std::collections::{HashMap, HashSet};

use acpc_protocol::events::Event;
use anyhow::ensure;
use uuid::Uuid;

use super::database::LocalEventStore;
use super::orm;

#[derive(Debug, Clone)]
pub struct LineageNode {
    pub logical_session_id: Uuid,
    pub parent_session_id: Option<Uuid>,
    pub fork_seq: Option<i64>,
    pub created_at_ms: i64,
}

pub async fn lineage_family(
    store: &LocalEventStore,
    logical_session_id: Uuid,
) -> anyhow::Result<Vec<LineageNode>> {
    let rows = lineage_rows(store).await?;
    let mut root_key = logical_session_id.to_string();
    let mut guard = 0usize;
    loop {
        guard += 1;
        ensure!(guard <= 64, "lineage parent chain is cyclic");
        let parent = rows
            .iter()
            .find(|row| row.logical_session_id.to_string() == root_key)
            .and_then(|row| row.parent_session_id.map(|id| id.to_string()));
        match parent {
            Some(parent) => root_key = parent,
            None => break,
        }
    }
    let root = Uuid::parse_str(&root_key).unwrap_or(logical_session_id);
    let mut family: Vec<LineageNode> = Vec::new();
    let mut stack = vec![root];
    let mut seen = HashSet::new();
    while let Some(current) = stack.pop() {
        if !seen.insert(current) {
            continue;
        }
        if let Some(row) = rows
            .iter()
            .find(|row| row.logical_session_id == current)
            .cloned()
        {
            for child in rows
                .iter()
                .filter(|candidate| candidate.parent_session_id == Some(current))
            {
                stack.push(child.logical_session_id);
            }
            family.push(row);
        }
    }
    family.sort_by_key(|row| row.created_at_ms);
    Ok(family)
}

async fn lineage_rows(store: &LocalEventStore) -> anyhow::Result<Vec<LineageNode>> {
    let mut db = store.db();
    let rows: Vec<orm::SessionRow> =
        toasty::stmt::Query::<toasty::stmt::List<orm::SessionRow>>::all()
            .exec(&mut db)
            .await?;
    let mut out = Vec::new();
    for row in rows {
        let Some(logical_session_id) = Uuid::parse_str(&row.logical_session_id).ok() else {
            continue;
        };
        out.push(LineageNode {
            logical_session_id,
            parent_session_id: row
                .parent_session_id
                .and_then(|value| Uuid::parse_str(value.as_str()).ok()),
            fork_seq: row.fork_seq,
            created_at_ms: row.created_at_ms,
        });
    }
    Ok(out)
}

pub(super) async fn turns_in_forks(
    store: &LocalEventStore,
) -> anyhow::Result<HashMap<String, i64>> {
    let mut db = store.db();
    let rows = toasty::sql::query(include_str!("turns_in_forks.sql"))
        .exec(&mut db)
        .await?;
    let forks = rows.iter().filter_map(|row| {
        let fields = &row.as_record()?.fields;
        let fork = crate::db::value_as_string(fields.first()?)?;
        Some((fork, crate::db::value_as_i64(fields.get(1)?)?))
    });
    Ok(forks.collect())
}

#[derive(Debug, Clone)]
pub struct TurnMark {
    pub seq: i64,
    pub end_seq: i64,
    pub preview: String,
}

pub async fn turn_index(
    store: &LocalEventStore,
    logical_session_id: Uuid,
) -> anyhow::Result<Vec<TurnMark>> {
    let head = store.head(logical_session_id).await?;
    let mut db = store.db();
    let rows = orm::SessionEventRow::filter(
        orm::SessionEventRow::fields()
            .logical_session_id()
            .eq(logical_session_id.to_string())
            .and(
                orm::SessionEventRow::fields()
                    .kind()
                    .eq("prompt_submitted".to_owned()),
            ),
    )
    .order_by(orm::SessionEventRow::fields().seq().asc())
    .exec(&mut db)
    .await?;
    let first_line = |text: &str| text.trim().lines().next().unwrap_or("").to_owned();
    let starts: Vec<(i64, String)> = rows
        .into_iter()
        .filter_map(|row| match serde_json::from_str(&row.payload) {
            Ok(Event::PromptSubmitted {
                text,
                steered: false,
                ..
            }) => Some((row.seq, first_line(&text).chars().take(80).collect())),
            _ => None,
        })
        .collect();
    let next_starts = starts.iter().skip(1).map(|(seq, _)| *seq);
    let ends: Vec<i64> = next_starts.map(|seq| seq - 1).chain([head]).collect();
    let turns = starts.into_iter().zip(ends);
    Ok(turns
        .map(|((seq, preview), end_seq)| TurnMark {
            seq,
            end_seq,
            preview,
        })
        .collect())
}

impl LocalEventStore {
    pub async fn latest_turn_start(&self, logical_session_id: Uuid) -> anyhow::Result<Option<i64>> {
        let prompts = self.prompts_of_conversation(logical_session_id).await?;
        let latest = prompts.iter().rfind(|prompt| !prompt.steered);
        Ok(latest.map(|prompt| prompt.seq))
    }
}
