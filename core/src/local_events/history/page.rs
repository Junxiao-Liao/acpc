use acpc_protocol::events::{Event, SessionEvent};
use acpc_protocol::history::HistoryPage;
use anyhow::{anyhow, bail, ensure};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::local_events::LocalEventStore;
use crate::local_events::history::facts::HandoffFacts;
use crate::local_events::history::fold::SparseState;

const CHECKPOINT_VERSION: i64 = 1;
pub(crate) const HISTORY_PAGE_VERSION: u32 = 1;
const COMPLETE_TURNS: usize = 12;
const CHECKPOINT_EVENT_INTERVAL: i64 = 256;

#[derive(Clone)]
struct Checkpoint {
    floor: i64,
    head: i64,
    state: Vec<SessionEvent>,
    facts: HandoffFacts,
}

impl LocalEventStore {
    pub async fn history_page(
        &self,
        logical_session_id: Uuid,
        before: Option<i64>,
    ) -> anyhow::Result<HistoryPage> {
        if before.is_some_and(|before| before < 1) {
            bail!("history cursor must be positive");
        }
        let store_head = self.head(logical_session_id).await?;
        let head = before.map_or(store_head, |before| (before - 1).min(store_head));
        let floor = self.page_floor(logical_session_id, head).await?;
        let state = self
            .sparse_state(logical_session_id, floor, store_head)
            .await?
            .events();
        let events = self
            .replay_range(logical_session_id, floor - 1, head)
            .await?;
        if head >= floor {
            ensure!(
                events.len() == usize::try_from(head - floor + 1).unwrap_or(0)
                    && events.first().is_some_and(|event| event.seq == floor)
                    && events.last().is_some_and(|event| event.seq == head),
                "history page tail is not contiguous"
            );
        } else {
            ensure!(events.is_empty(), "history page tail is not contiguous");
        }
        if before.is_none() && self.data_dir().is_some() {
            let checkpoint = self.load_checkpoint(logical_session_id).await?;
            let stale = checkpoint
                .as_ref()
                .is_none_or(|checkpoint| checkpoint.floor != floor || checkpoint.head != head);
            if stale {
                let facts = self
                    .handoff_facts_at(logical_session_id, head)
                    .await?
                    .flushed();
                self.save_checkpoint(logical_session_id, floor, head, &state, &facts)
                    .await?;
            }
        }
        Ok(HistoryPage {
            version: HISTORY_PAGE_VERSION,
            logical_session_id,
            head,
            floor,
            before,
            state,
            events,
        })
    }

    pub(crate) async fn handoff_facts(
        &self,
        logical_session_id: Uuid,
    ) -> anyhow::Result<HandoffFacts> {
        let head = self.head(logical_session_id).await?;
        self.handoff_facts_at(logical_session_id, head).await
    }

    pub(crate) async fn advance_checkpoint(&self, logical_session_id: Uuid) -> anyhow::Result<()> {
        if self.data_dir().is_none() {
            return Ok(());
        }
        let _guard = self.history_cache_lock.lock().await;
        let head = self.head(logical_session_id).await?;
        let floor = self.page_floor(logical_session_id, head).await?;
        let existing = self.load_checkpoint(logical_session_id).await?;
        let needed = match existing.as_ref() {
            None => true,
            Some(checkpoint) if checkpoint.floor != floor => true,
            Some(checkpoint) => head.saturating_sub(checkpoint.head) >= CHECKPOINT_EVENT_INTERVAL,
        };
        if !needed {
            return Ok(());
        }
        let state = self
            .sparse_state(logical_session_id, floor, head)
            .await?
            .events();
        let facts = self
            .handoff_facts_at(logical_session_id, head)
            .await?
            .flushed();
        self.save_checkpoint(logical_session_id, floor, head, &state, &facts)
            .await
    }

    async fn handoff_facts_at(
        &self,
        logical_session_id: Uuid,
        head: i64,
    ) -> anyhow::Result<HandoffFacts> {
        let mut facts = HandoffFacts::default();
        let mut after = 0;
        if let Some(checkpoint) = self.load_checkpoint(logical_session_id).await?
            && checkpoint.head <= head
        {
            facts = checkpoint.facts;
            after = checkpoint.head;
        }
        facts = self
            .fold_range(
                logical_session_id,
                after,
                head,
                facts,
                |mut facts, event| {
                    facts.apply(&event);
                    Ok(facts)
                },
            )
            .await?;
        facts.covered_head = head;
        Ok(facts)
    }

    async fn sparse_state(
        &self,
        logical_session_id: Uuid,
        floor: i64,
        store_head: i64,
    ) -> anyhow::Result<SparseState> {
        let mut sparse = SparseState::default();
        let mut after = 0;
        if floor > 1
            && let Some(checkpoint) = self.load_checkpoint(logical_session_id).await?
            && checkpoint.floor <= floor
            && checkpoint.head <= store_head
        {
            sparse = SparseState::from_events(checkpoint.state)?;
            after = checkpoint.floor - 1;
        }
        let end = floor - 1;
        self.fold_range(
            logical_session_id,
            after,
            end,
            sparse,
            |mut sparse, event| {
                sparse.apply(event)?;
                Ok(sparse)
            },
        )
        .await
    }

    async fn page_floor(&self, logical_session_id: Uuid, head: i64) -> anyhow::Result<i64> {
        if head <= 0 {
            return Ok(1);
        }
        let guard = self.read_connection().await?;
        let connection = guard
            .as_ref()
            .ok_or_else(|| anyhow!("database connection unavailable"))?;
        let key = logical_session_id.to_string();
        let mut rows = connection
            .query(
                "SELECT seq, payload FROM session_events WHERE logical_session_id = ?1 AND kind IN ('prompt_finished', 'prompt_cancelled', 'prompt_failed') AND seq <= ?2 ORDER BY seq DESC LIMIT ?3",
                turso::params![key.clone(), head, COMPLETE_TURNS as i64],
            )
            .await?;
        let mut completions = Vec::new();
        while let Some(row) = rows.next().await? {
            let seq: i64 = row.get(0)?;
            let payload: String = row.get(1)?;
            completions.push((seq, payload));
        }
        drop(rows);
        if completions.len() < COMPLETE_TURNS {
            return Ok(1);
        }
        let Some((completion_seq, completion_payload)) = completions.last() else {
            return Ok(1);
        };
        let completion_event: Event = serde_json::from_str(completion_payload)
            .map_err(|_| anyhow!("stored turn completion is invalid"))?;
        let completion_turn = match completion_event {
            Event::PromptCancelled { turn_id } => Some(turn_id),
            Event::PromptFinished { turn_id } | Event::PromptFailed { turn_id, .. } => turn_id,
            _ => None,
        };
        let mut rows = connection
            .query(
                "SELECT seq, payload FROM session_events WHERE logical_session_id = ?1 AND kind = 'prompt_submitted' AND seq <= ?2 ORDER BY seq DESC",
                turso::params![key, completion_seq],
            )
            .await?;
        let mut nearest = None;
        while let Some(row) = rows.next().await? {
            let seq: i64 = row.get(0)?;
            let payload: String = row.get(1)?;
            if nearest.is_none() {
                nearest = Some(seq);
            }
            let event: Event = serde_json::from_str(&payload)
                .map_err(|_| anyhow!("stored prompt submission is invalid"))?;
            let Event::PromptSubmitted {
                turn_id, steered, ..
            } = event
            else {
                continue;
            };
            if !steered && (completion_turn.is_none() || turn_id == completion_turn) {
                return Ok(seq);
            }
        }
        Ok(nearest.unwrap_or(1))
    }

    async fn fold_range<T>(
        &self,
        logical_session_id: Uuid,
        after_seq: i64,
        end_seq: i64,
        mut folded: T,
        mut apply: impl FnMut(T, SessionEvent) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        let mut cursor = after_seq.max(0);
        if cursor >= end_seq {
            return Ok(folded);
        }
        let connection = self.connection().await?;
        let key = logical_session_id.to_string();
        let mut rows = connection
            .query(
                "SELECT seq, payload FROM session_events WHERE logical_session_id = ?1 AND seq > ?2 AND seq <= ?3 ORDER BY seq",
                turso::params![key, cursor, end_seq],
            )
            .await?;
        let mut count = 0usize;
        while let Some(row) = rows.next().await? {
            let seq: i64 = row.get(0)?;
            let payload: String = row.get(1)?;
            ensure!(seq == cursor + 1, "non-contiguous history");
            let event: Event = serde_json::from_str(&payload)
                .map_err(|_| anyhow!("stored session event is invalid"))?;
            cursor = seq;
            folded = apply(
                folded,
                SessionEvent {
                    logical_session_id,
                    seq,
                    event,
                },
            )?;
            count += 1;
            if count.is_multiple_of(256) {
                tokio::task::yield_now().await;
            }
        }
        ensure!(cursor == end_seq, "session history stopped advancing");
        Ok(folded)
    }

    async fn replay_range(
        &self,
        logical_session_id: Uuid,
        after_seq: i64,
        end_seq: i64,
    ) -> anyhow::Result<Vec<SessionEvent>> {
        let mut cursor = after_seq.max(0);
        let mut events = Vec::new();
        while cursor < end_seq {
            let page = self.replay(logical_session_id, cursor).await?;
            ensure!(!page.is_empty(), "session history stopped advancing");
            let before = cursor;
            for event in page {
                if event.seq > end_seq {
                    break;
                }
                ensure!(
                    event.logical_session_id == logical_session_id && event.seq == cursor + 1,
                    "non-contiguous history"
                );
                cursor = event.seq;
                events.push(event);
            }
            ensure!(cursor > before, "session history stopped advancing");
            tokio::task::yield_now().await;
        }
        Ok(events)
    }

    async fn load_checkpoint(
        &self,
        logical_session_id: Uuid,
    ) -> anyhow::Result<Option<Checkpoint>> {
        if self.data_dir().is_none() {
            return Ok(None);
        }
        let guard = self.read_connection().await?;
        let connection = guard
            .as_ref()
            .ok_or_else(|| anyhow!("database connection unavailable"))?;
        let key = logical_session_id.to_string();
        let mut rows = connection
            .query(
                "SELECT version, floor, head, state_json, facts_json, checksum FROM session_history_checkpoints WHERE logical_session_id = ?1",
                turso::params![key],
            )
            .await?;
        let Some(row) = rows.next().await? else {
            return Ok(None);
        };
        let version: i64 = row.get(0)?;
        let floor: i64 = row.get(1)?;
        let head: i64 = row.get(2)?;
        let state_json: String = row.get(3)?;
        let facts_json: String = row.get(4)?;
        let checksum: String = row.get(5)?;
        drop(rows);
        if version != CHECKPOINT_VERSION
            || checksum
                != checkpoint_checksum(
                    logical_session_id,
                    version,
                    floor,
                    head,
                    &state_json,
                    &facts_json,
                )
        {
            return Ok(None);
        }
        let state = serde_json::from_str::<Vec<SessionEvent>>(&state_json);
        let facts = serde_json::from_str::<HandoffFacts>(&facts_json);
        let (state, facts) = match (state, facts) {
            (Ok(state), Ok(facts)) => (state, facts),
            _ => return Ok(None),
        };
        if facts.covered_head != head
            || state
                .iter()
                .any(|event| event.logical_session_id != logical_session_id || event.seq >= floor)
        {
            return Ok(None);
        }
        Ok(Some(Checkpoint {
            floor,
            head,
            state,
            facts,
        }))
    }

    async fn save_checkpoint(
        &self,
        logical_session_id: Uuid,
        floor: i64,
        head: i64,
        state: &[SessionEvent],
        facts: &HandoffFacts,
    ) -> anyhow::Result<()> {
        let state_json = serde_json::to_string(state)?;
        let facts_json = serde_json::to_string(facts)?;
        let checksum = checkpoint_checksum(
            logical_session_id,
            CHECKPOINT_VERSION,
            floor,
            head,
            &state_json,
            &facts_json,
        );
        let _guard = self.writer.lock().await;
        let connection = self.connection().await?;
        connection
            .execute(
                "INSERT OR REPLACE INTO session_history_checkpoints (logical_session_id, version, floor, head, state_json, facts_json, checksum, updated_at_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                turso::params![
                    logical_session_id.to_string(),
                    CHECKPOINT_VERSION,
                    floor,
                    head,
                    state_json,
                    facts_json,
                    checksum,
                    crate::local_events::database::now_ms()?,
                ],
            )
            .await?;
        Ok(())
    }
}

fn checkpoint_checksum(
    logical_session_id: Uuid,
    version: i64,
    floor: i64,
    head: i64,
    state_json: &str,
    facts_json: &str,
) -> String {
    let input = format!(
        "acpc-history-checkpoint\n{version}\n{logical_session_id}\n{floor}\n{head}\n{state_json}\n{facts_json}"
    );
    hex::encode(Sha256::digest(input.as_bytes()))
}
