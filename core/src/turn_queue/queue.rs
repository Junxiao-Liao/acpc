use std::collections::VecDeque;
use std::sync::Arc;

use acpc_protocol::events::{Event, SessionEvent};
use anyhow::ensure;
use tokio::sync::{Mutex, broadcast};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::local_events::LocalEventStore;
use crate::turn_queue::{QueuedTurn, TurnOutcome};

const WAITING_LIMIT: usize = 16;
const PROMPT_LIMIT_BYTES: usize = 64 * 1024;
const EVENT_CHANNEL_CAPACITY: usize = 64;

struct State {
    waiting: VecDeque<QueuedTurn>,
    active: Option<QueuedTurn>,
}

#[derive(Clone)]
pub struct TurnQueue {
    store: LocalEventStore,
    session_id: Uuid,
    state: Arc<Mutex<State>>,
    events: broadcast::Sender<SessionEvent>,
}

impl TurnQueue {
    pub fn new(store: LocalEventStore, session_id: Uuid) -> Self {
        let (events, _) = broadcast::channel(EVENT_CHANNEL_CAPACITY);
        Self {
            store,
            session_id,
            state: Arc::new(Mutex::new(State {
                waiting: VecDeque::new(),
                active: None,
            })),
            events,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<SessionEvent> {
        self.events.subscribe()
    }

    pub(crate) async fn is_idle(&self) -> bool {
        let state = self.state.lock().await;
        state.active.is_none() && state.waiting.is_empty()
    }

    pub async fn submit(&self, text: String) -> anyhow::Result<Uuid> {
        ensure!(
            !text.trim().is_empty(),
            "queued prompt must not be whitespace"
        );
        ensure!(
            text.len() <= PROMPT_LIMIT_BYTES,
            "queued prompt exceeds the local size limit"
        );
        let id = Uuid::new_v4();
        let mut state = self.state.lock().await;
        ensure!(
            state.waiting.len() < WAITING_LIMIT,
            "queued prompt limit reached"
        );
        let committed = self
            .store
            .append(
                self.session_id,
                Event::PromptQueued {
                    turn_id: id,
                    text: text.clone(),
                },
            )
            .await?;
        state.waiting.push_back(QueuedTurn {
            id,
            text,
            cancellation: CancellationToken::new(),
        });
        let _ = self.events.send(committed);
        Ok(id)
    }

    pub async fn begin_next(&self) -> anyhow::Result<Option<QueuedTurn>> {
        let mut state = self.state.lock().await;
        if state.active.is_some() {
            return Ok(None);
        }
        let Some(next) = state.waiting.front().cloned() else {
            return Ok(None);
        };
        let committed = self
            .store
            .append(
                self.session_id,
                Event::PromptSubmitted {
                    text: next.text.clone(),
                    turn_id: Some(next.id),
                },
            )
            .await?;
        let next = state
            .waiting
            .pop_front()
            .ok_or_else(|| anyhow::anyhow!("queued prompt disappeared"))?;
        state.active = Some(next.clone());
        let _ = self.events.send(committed);
        Ok(Some(next))
    }

    pub async fn finish(&self, id: Uuid, outcome: TurnOutcome) -> anyhow::Result<()> {
        let mut state = self.state.lock().await;
        ensure!(
            state.active.as_ref().is_some_and(|active| active.id == id),
            "turn is not active"
        );
        let event = match outcome {
            TurnOutcome::Finished => Event::PromptFinished { turn_id: Some(id) },
            TurnOutcome::Cancelled => Event::PromptCancelled { turn_id: id },
            TurnOutcome::Failed => Event::PromptFailed { turn_id: Some(id) },
        };
        let committed = self.store.append(self.session_id, event).await?;
        state.active = None;
        let _ = self.events.send(committed);
        Ok(())
    }

    pub async fn cancel_active(&self, id: Uuid) -> anyhow::Result<bool> {
        let state = self.state.lock().await;
        let Some(active) = state.active.as_ref() else {
            return Ok(false);
        };
        if active.id != id || active.cancellation.is_cancelled() {
            return Ok(false);
        }
        let committed = self
            .store
            .append(
                self.session_id,
                Event::PromptCancelRequested { turn_id: id },
            )
            .await?;
        active.cancellation.cancel();
        let _ = self.events.send(committed);
        Ok(true)
    }

    pub async fn discard_waiting(&self) -> anyhow::Result<()> {
        let mut state = self.state.lock().await;
        if state.waiting.is_empty() {
            return Ok(());
        }
        let events = state
            .waiting
            .iter()
            .map(|turn| Event::QueuedPromptDiscarded { turn_id: turn.id })
            .collect();
        let committed = self.store.append_batch(self.session_id, events).await?;
        state.waiting.clear();
        for event in committed {
            let _ = self.events.send(event);
        }
        Ok(())
    }
}
