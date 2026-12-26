use std::collections::{HashSet, VecDeque};
use std::sync::Arc;

use acpc_protocol::events::{Event, SessionEvent};
use acpc_protocol::orchestration::ResearchRequest;
use anyhow::ensure;
use rust_i18n::t;
use tokio::sync::{Mutex, broadcast};
use uuid::Uuid;

use super::strings::{
    MESSAGE_TOO_LONG, QUEUED_PROMPT_CHANGED, QUEUED_PROMPT_DISAPPEARED, QUEUED_PROMPT_WHITESPACE,
    TURN_BECAME_ACTIVE, TURN_NOT_ACTIVE,
};
use crate::local_events::LocalEventStore;
use crate::research::continued_question;
use crate::turn_queue::{Cancellation, CancellationOrigin, QueuedTurn, TurnOutcome};

const MESSAGE_LIMIT_MEBIBYTES: usize = 4;
const MESSAGE_LIMIT_BYTES: usize = MESSAGE_LIMIT_MEBIBYTES * 1024 * 1024;
const EVENT_CHANNEL_CAPACITY: usize = 64;

struct State {
    waiting: VecDeque<QueuedTurn>,
    active: Option<QueuedTurn>,
    finishing: HashSet<Uuid>,
    handed_over: HashSet<Uuid>,
}

#[derive(Clone)]
pub struct TurnQueue {
    store: LocalEventStore,
    session_id: Uuid,
    state: Arc<Mutex<State>>,
    mutation: Arc<Mutex<()>>,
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
                finishing: HashSet::new(),
                handed_over: HashSet::new(),
            })),
            mutation: Arc::new(Mutex::new(())),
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
        self.submit_prompt(text, None).await
    }

    pub async fn submit_prompt(
        &self,
        text: String,
        research: Option<ResearchRequest>,
    ) -> anyhow::Result<Uuid> {
        let text = match research.as_ref().and_then(|request| request.continues) {
            Some(run) => {
                Box::pin(continued_question(&self.store, self.session_id, run, text)).await?
            }
            None => text,
        };
        ensure!(
            !text.trim().is_empty(),
            t!(QUEUED_PROMPT_WHITESPACE).to_string()
        );
        ensure!(
            text.len() <= MESSAGE_LIMIT_BYTES,
            t!(MESSAGE_TOO_LONG, mebibytes = MESSAGE_LIMIT_MEBIBYTES).to_string()
        );
        let added = Box::pin(self.add_waiting(text, research));
        self.store.unless_storage_fails(added).await
    }

    async fn add_waiting(
        &self,
        text: String,
        research: Option<ResearchRequest>,
    ) -> anyhow::Result<Uuid> {
        let id = Uuid::new_v4();
        let _mutation = self.mutation.lock().await;
        let committed = self
            .store
            .append(
                self.session_id,
                Event::PromptQueued {
                    turn_id: id,
                    text: text.clone(),
                    research: research.clone(),
                },
            )
            .await?;
        let mut state = self.state.lock().await;
        state.waiting.push_back(QueuedTurn {
            id,
            text,
            research,
            cancellation: Cancellation::default(),
        });
        let _ = self.events.send(committed);
        Ok(id)
    }

    pub(crate) async fn message_waits_first(&self) -> bool {
        self.state
            .lock()
            .await
            .waiting
            .front()
            .is_some_and(|turn| turn.research.is_none())
    }

    pub(crate) async fn hand_over_waiting(&self, already_handed_over: usize) -> Vec<String> {
        let _mutation = self.mutation.lock().await;
        let mut state = self.state.lock().await;
        let turns: Vec<_> = state
            .waiting
            .iter()
            .take_while(|turn| turn.research.is_none())
            .skip(already_handed_over)
            .map(|turn| (turn.id, turn.text.clone()))
            .collect();
        state.handed_over.extend(turns.iter().map(|(id, _)| *id));
        turns.into_iter().map(|(_, text)| text).collect()
    }

    pub(crate) async fn promote_waiting_front(
        &self,
        active_id: Uuid,
        expected_text: &str,
    ) -> anyhow::Result<bool> {
        self.promote(active_id, |waiting| {
            waiting.front().filter(|turn| turn.text == expected_text)
        })
        .await
    }

    pub(crate) async fn promote_waiting(&self, active_id: Uuid, id: Uuid) -> anyhow::Result<bool> {
        self.promote(active_id, |waiting| {
            waiting.iter().find(|turn| turn.id == id)
        })
        .await
    }

    async fn promote(
        &self,
        active_id: Uuid,
        choose: impl FnOnce(&VecDeque<QueuedTurn>) -> Option<&QueuedTurn>,
    ) -> anyhow::Result<bool> {
        let _mutation = self.mutation.lock().await;
        let next = {
            let state = self.state.lock().await;
            if !state
                .active
                .as_ref()
                .is_some_and(|active| active.id == active_id)
            {
                return Ok(false);
            }
            let next = choose(&state.waiting).filter(|turn| turn.research.is_none());
            let Some(next) = next.cloned() else {
                return Ok(false);
            };
            next
        };
        let committed = self
            .store
            .append(
                self.session_id,
                Event::PromptSubmitted {
                    text: next.text.clone(),
                    turn_id: Some(active_id),
                    source_turn_id: Some(next.id),
                    steered: true,
                    research: None,
                },
            )
            .await?;
        let mut state = self.state.lock().await;
        let is_active = state
            .active
            .as_ref()
            .is_some_and(|active| active.id == active_id);
        let place = state.waiting.iter().position(|turn| turn.id == next.id);
        let Some(place) = place.filter(|_| is_active) else {
            return Ok(false);
        };
        state.waiting.remove(place);
        let _ = self.events.send(committed);
        Ok(true)
    }

    pub async fn begin_next(&self) -> anyhow::Result<Option<QueuedTurn>> {
        let _mutation = self.mutation.lock().await;
        let next = {
            let state = self.state.lock().await;
            if state.active.is_some() {
                return Ok(None);
            }
            let Some(next) = state.waiting.front().cloned() else {
                return Ok(None);
            };
            next
        };
        let committed = self
            .store
            .append(
                self.session_id,
                Event::PromptSubmitted {
                    text: next.text.clone(),
                    turn_id: Some(next.id),
                    source_turn_id: Some(next.id),
                    steered: false,
                    research: next.research.clone(),
                },
            )
            .await?;
        let mut state = self.state.lock().await;
        ensure!(state.active.is_none(), t!(TURN_BECAME_ACTIVE).to_string());
        let popped = state
            .waiting
            .pop_front()
            .ok_or_else(|| anyhow::anyhow!(t!(QUEUED_PROMPT_DISAPPEARED).to_string()))?;
        ensure!(popped.id == next.id, t!(QUEUED_PROMPT_CHANGED).to_string());
        state.active = Some(popped.clone());
        state.handed_over.clear();
        let _ = self.events.send(committed);
        Ok(Some(popped))
    }

    pub async fn finish(&self, id: Uuid, outcome: TurnOutcome) -> anyhow::Result<()> {
        self.finish_with_reason(id, outcome, None).await
    }

    pub async fn finish_with_reason(
        &self,
        id: Uuid,
        outcome: TurnOutcome,
        reason: Option<String>,
    ) -> anyhow::Result<()> {
        let _mutation = self.mutation.lock().await;
        let (active, outcome) = {
            let mut state = self.state.lock().await;
            ensure!(
                state.active.as_ref().is_some_and(|active| active.id == id)
                    && !state.finishing.contains(&id),
                t!(TURN_NOT_ACTIVE).to_string()
            );
            state.finishing.insert(id);
            let active = state
                .active
                .as_ref()
                .cloned()
                .ok_or_else(|| anyhow::anyhow!(t!(TURN_NOT_ACTIVE).to_string()))?;
            let outcome = if active.cancellation.is_cancelled() {
                TurnOutcome::Cancelled
            } else {
                outcome
            };
            (active, outcome)
        };
        let event = outcome.event(id, reason);
        let committed = match self.store.append(self.session_id, event).await {
            Ok(committed) => committed,
            Err(error) => {
                self.state.lock().await.finishing.remove(&id);
                return Err(error);
            }
        };
        let mut state = self.state.lock().await;
        state.finishing.remove(&id);
        ensure!(
            state
                .active
                .as_ref()
                .is_some_and(|current| current.id == active.id),
            t!(TURN_NOT_ACTIVE).to_string()
        );
        state.active = None;
        let _ = self.events.send(committed);
        Ok(())
    }

    pub async fn cancel_active(&self, id: Uuid) -> anyhow::Result<bool> {
        self.cancel_active_because(id, CancellationOrigin::ExplicitTurnCancel)
            .await
    }

    pub(crate) async fn cancel_active_because(
        &self,
        id: Uuid,
        origin: CancellationOrigin,
    ) -> anyhow::Result<bool> {
        let written = {
            let state = self.state.lock().await;
            let running = state.active.as_ref().filter(|active| {
                active.id == id
                    && !active.cancellation.is_cancelled()
                    && !state.finishing.contains(&id)
            });
            let Some(active) = running else {
                return Ok(false);
            };
            active.cancellation.cancel(origin);
            let event = Event::PromptCancelRequested { turn_id: id };
            self.store.start_append(self.session_id, vec![event]).await
        };
        let events = self.events.clone();
        self.store
            .see_written(written?, move |committed| {
                for event in committed.iter() {
                    let _ = events.send(event.clone());
                }
            })
            .await;
        Ok(true)
    }

    pub async fn withdraw(&self, id: Uuid) -> anyhow::Result<bool> {
        let removed = Box::pin(self.remove_waiting(id));
        self.store.unless_storage_fails(removed).await
    }

    async fn remove_waiting(&self, id: Uuid) -> anyhow::Result<bool> {
        let _mutation = self.mutation.lock().await;
        {
            let state = self.state.lock().await;
            if state.handed_over.contains(&id) || !state.waiting.iter().any(|turn| turn.id == id) {
                return Ok(false);
            }
        }
        let committed = self
            .store
            .append(
                self.session_id,
                Event::QueuedPromptDiscarded { turn_id: id },
            )
            .await?;
        self.state.lock().await.waiting.retain(|turn| turn.id != id);
        let _ = self.events.send(committed);
        Ok(true)
    }

    pub(crate) async fn cancel_active_turn(&self) {
        if let Some(active) = self.state.lock().await.active.as_ref() {
            active
                .cancellation
                .cancel(CancellationOrigin::SessionShutdown);
        }
    }

    pub async fn discard_waiting(&self) -> anyhow::Result<()> {
        let _mutation = self.mutation.lock().await;
        let events = {
            let state = self.state.lock().await;
            if state.waiting.is_empty() {
                return Ok(());
            }
            state
                .waiting
                .iter()
                .map(|turn| Event::QueuedPromptDiscarded { turn_id: turn.id })
                .collect::<Vec<_>>()
        };
        let committed = self.store.append_batch(self.session_id, events).await?;
        let mut state = self.state.lock().await;
        state.waiting.clear();
        state.handed_over.clear();
        drop(state);
        for event in committed {
            let _ = self.events.send(event);
        }
        Ok(())
    }
}
