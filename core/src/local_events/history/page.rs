use acpc_protocol::events::{Event, SessionEvent};
use acpc_protocol::history::HistoryPage;
use anyhow::{anyhow, bail, ensure};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::local_events::LocalEventStore;
use crate::local_events::history::facts::HandoffFacts;
use crate::local_events::history::fold::SparseState;
use crate::local_events::orm;

const CHECKPOINT_VERSION: i64 = 2;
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

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "a second caller waits for the checkpoint instead of computing it again"
    )]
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

    pub(crate) async fn handoff_facts_at(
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
                sparse.apply(event);
                Ok(sparse)
            },
        )
        .await
    }

    async fn page_floor(&self, logical_session_id: Uuid, head: i64) -> anyhow::Result<i64> {
        if head <= 0 {
            return Ok(1);
        }
        let mut db = self.db();
        let key = logical_session_id.to_string();
        let completion_rows = orm::SessionEventRow::filter(
            orm::SessionEventRow::fields()
                .logical_session_id()
                .eq(&key)
                .and(orm::SessionEventRow::fields().kind().in_list(vec![
                    "prompt_finished".to_owned(),
                    "prompt_cancelled".to_owned(),
                    "prompt_failed".to_owned(),
                ]))
                .and(orm::SessionEventRow::fields().seq().le(head)),
        )
        .order_by(orm::SessionEventRow::fields().seq().desc())
        .limit(COMPLETE_TURNS)
        .exec(&mut db)
        .await?;
        if completion_rows.len() < COMPLETE_TURNS {
            return Ok(1);
        }
        let Some(completion_row) = completion_rows.last() else {
            return Ok(1);
        };
        let completion_seq = completion_row.seq;
        let completion_event: Event = serde_json::from_str(&completion_row.payload)
            .map_err(|_| anyhow!("stored turn completion is invalid"))?;
        let completion_turn = match completion_event {
            Event::PromptCancelled { turn_id } => Some(turn_id),
            Event::PromptFinished { turn_id } | Event::PromptFailed { turn_id, .. } => turn_id,
            _ => None,
        };
        let submission_rows = orm::SessionEventRow::filter(
            orm::SessionEventRow::fields()
                .logical_session_id()
                .eq(&key)
                .and(
                    orm::SessionEventRow::fields()
                        .kind()
                        .eq("prompt_submitted".to_owned()),
                )
                .and(orm::SessionEventRow::fields().seq().le(completion_seq)),
        )
        .order_by(orm::SessionEventRow::fields().seq().desc())
        .exec(&mut db)
        .await?;
        let mut nearest = None;
        for row in submission_rows {
            if nearest.is_none() {
                nearest = Some(row.seq);
            }
            let event: Event = serde_json::from_str(&row.payload)
                .map_err(|_| anyhow!("stored prompt submission is invalid"))?;
            let Event::PromptSubmitted {
                turn_id, steered, ..
            } = event
            else {
                continue;
            };
            if !steered && (completion_turn.is_none() || turn_id == completion_turn) {
                return Ok(row.seq);
            }
        }
        Ok(nearest.unwrap_or(1))
    }

    pub(crate) async fn fold_range<T>(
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
        let mut db = self.db();
        let key = logical_session_id.to_string();
        while cursor < end_seq {
            let rows = orm::SessionEventRow::filter(
                orm::SessionEventRow::fields()
                    .logical_session_id()
                    .eq(&key)
                    .and(orm::SessionEventRow::fields().seq().gt(cursor))
                    .and(orm::SessionEventRow::fields().seq().le(end_seq)),
            )
            .order_by(orm::SessionEventRow::fields().seq().asc())
            .limit(256)
            .exec(&mut db)
            .await?;
            ensure!(!rows.is_empty(), "session history stopped advancing");
            for row in rows {
                ensure!(row.seq == cursor + 1, "non-contiguous history");
                let event: Event = serde_json::from_str(&row.payload)
                    .map_err(|_| anyhow!("stored session event is invalid"))?;
                cursor = row.seq;
                folded = apply(
                    folded,
                    SessionEvent {
                        logical_session_id,
                        seq: row.seq,
                        event,
                    },
                )?;
            }
            tokio::task::yield_now().await;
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
        let mut db = self.db();
        let key = logical_session_id.to_string();
        let Some(row) = orm::SessionHistoryCheckpointRow::filter_by_logical_session_id(&key)
            .first()
            .exec(&mut db)
            .await?
        else {
            return Ok(None);
        };
        let version = row.version;
        let floor = row.floor;
        let head = row.head;
        let state_json = row.state_json;
        let facts_json = row.facts_json;
        let checksum = row.checksum;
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
        let (Ok(state), Ok(facts)) = (state, facts) else {
            return Ok(None);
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
        self.write_exclusively(async move |mut db| {
            orm::SessionHistoryCheckpointRow::upsert_by_logical_session_id(
                logical_session_id.to_string(),
            )
            .version(CHECKPOINT_VERSION)
            .floor(floor)
            .head(head)
            .state_json(state_json)
            .facts_json(facts_json)
            .checksum(checksum)
            .updated_at_ms(crate::local_events::database::now_ms()?)
            .exec(&mut db)
            .await?;
            Ok(())
        })
        .await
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
