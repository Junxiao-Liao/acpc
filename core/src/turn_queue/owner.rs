use std::collections::{HashSet, VecDeque};
use std::sync::Arc;

use acpc_protocol::events::{Event, SessionEvent};
use acpc_protocol::orchestration::ResearchRequest;
use anyhow::anyhow;
use futures_util::future::BoxFuture;
use rust_i18n::t;
use tokio::sync::{broadcast, mpsc, oneshot};
use uuid::Uuid;

use super::strings::TURN_NOT_ACTIVE;
use super::{Cancellation, CancellationOrigin, QueuedTurn, TurnOutcome};
use crate::local_events::LocalEventStore;

type Reply<T> = oneshot::Sender<T>;
type FallibleReply<T> = Reply<anyhow::Result<T>>;
type Stored = anyhow::Result<Vec<SessionEvent>>;
pub(super) type CancellationWrite = BoxFuture<'static, anyhow::Result<Arc<[SessionEvent]>>>;

pub(super) enum Question {
    IsIdle(Reply<bool>),
    MessageWaitsFirst(Reply<bool>),
    CanPromote(Uuid, Uuid, Reply<bool>),
    WaitingSinceStart(Uuid, Reply<Vec<QueuedTurn>>),
    CancelActive(
        Uuid,
        CancellationOrigin,
        FallibleReply<Option<CancellationWrite>>,
    ),
    CancelForShutdown(Reply<()>),
}

pub(super) enum Change {
    Add(String, Option<ResearchRequest>, FallibleReply<Uuid>),
    HandOverWaiting(usize, Reply<Vec<String>>),
    Promote(Uuid, WaitingTurn, FallibleReply<bool>),
    BeginNext(FallibleReply<Option<QueuedTurn>>),
    Finish(Uuid, TurnOutcome, Option<String>, FallibleReply<()>),
    Withdraw(Uuid, FallibleReply<bool>),
    DiscardWaiting(FallibleReply<()>),
}

pub(super) enum WaitingTurn {
    FirstWithText(String),
    WithId(Uuid),
}

pub(super) struct Owner {
    store: LocalEventStore,
    session_id: Uuid,
    events: broadcast::Sender<SessionEvent>,
    questions: mpsc::UnboundedReceiver<Question>,
    waiting: VecDeque<QueuedTurn>,
    active: Option<QueuedTurn>,
    waiting_before_start: HashSet<Uuid>,
    finishing: bool,
    handed_over: HashSet<Uuid>,
}

impl Owner {
    pub(super) fn new(
        store: LocalEventStore,
        session_id: Uuid,
        events: broadcast::Sender<SessionEvent>,
        questions: mpsc::UnboundedReceiver<Question>,
    ) -> Self {
        Self {
            store,
            session_id,
            events,
            questions,
            waiting: VecDeque::new(),
            active: None,
            waiting_before_start: HashSet::new(),
            finishing: false,
            handed_over: HashSet::new(),
        }
    }

    pub(super) async fn run(mut self, mut changes: mpsc::UnboundedReceiver<Change>) {
        loop {
            tokio::select! {
                biased;
                Some(question) = self.questions.recv() => self.answer(question).await,
                change = changes.recv() => match change {
                    Some(change) => self.make(change).await,
                    None => return,
                },
            }
        }
    }

    async fn answer(&mut self, question: Question) {
        match question {
            Question::IsIdle(reply) => {
                let _ = reply.send(self.active.is_none() && self.waiting.is_empty());
            }
            Question::MessageWaitsFirst(reply) => {
                let first = self.waiting.front();
                let _ = reply.send(first.is_some_and(QueuedTurn::may_join_running_turn));
            }
            Question::CanPromote(active_id, id, reply) => {
                let can_promote = self.is_active(active_id)
                    && self
                        .waiting
                        .iter()
                        .take_while(|turn| turn.may_join_running_turn())
                        .any(|turn| turn.id == id);
                let _ = reply.send(can_promote);
            }
            Question::WaitingSinceStart(active_id, reply) => {
                let since_start = self.waiting.iter().filter(|turn| {
                    self.is_active(active_id) && !self.waiting_before_start.contains(&turn.id)
                });
                let _ = reply.send(since_start.cloned().collect());
            }
            Question::CancelActive(id, origin, reply) => {
                let _ = reply.send(self.cancel_active(id, origin).await);
            }
            Question::CancelForShutdown(reply) => {
                if let Some(active) = &self.active {
                    active
                        .cancellation
                        .cancel(CancellationOrigin::SessionShutdown);
                }
                let _ = reply.send(());
            }
        }
    }

    async fn make(&mut self, change: Change) {
        match change {
            Change::Add(text, research, mut reply) => {
                let added = self.add(text, research, &mut reply).await;
                respond(reply, added);
            }
            Change::HandOverWaiting(already_handed_over, reply) => {
                let _ = reply.send(self.hand_over_waiting(already_handed_over));
            }
            Change::Promote(active_id, waiting, mut reply) => {
                let promoted = self.promote(active_id, &waiting, &mut reply).await;
                respond(reply, promoted);
            }
            Change::BeginNext(mut reply) => {
                let begun = self.begin_next(&mut reply).await;
                respond(reply, begun);
            }
            Change::Finish(id, outcome, reason, mut reply) => {
                let finished = self.finish(id, outcome, reason, &mut reply).await;
                respond(reply, finished);
            }
            Change::Withdraw(id, mut reply) => {
                let withdrawn = self.withdraw(id, &mut reply).await;
                respond(reply, withdrawn);
            }
            Change::DiscardWaiting(mut reply) => {
                let discarded = self.discard_waiting(&mut reply).await;
                respond(reply, discarded);
            }
        }
    }

    async fn stored<T>(&mut self, events: Vec<Event>, reply: &mut Reply<T>) -> Option<Stored> {
        let store = self.store.clone();
        let session_id = self.session_id;
        let stored = store.append_batch(session_id, events);
        tokio::pin!(stored);
        loop {
            tokio::select! {
                biased;
                Some(question) = self.questions.recv() => self.answer(question).await,
                stored = &mut stored => return Some(stored),
                () = reply.closed() => return None,
            }
        }
    }

    fn publish(&self, stored: Vec<SessionEvent>) {
        for event in stored {
            let _ = self.events.send(event);
        }
    }

    async fn add(
        &mut self,
        text: String,
        research: Option<ResearchRequest>,
        reply: &mut FallibleReply<Uuid>,
    ) -> Option<anyhow::Result<Uuid>> {
        let id = Uuid::new_v4();
        let queued = Event::PromptQueued {
            turn_id: id,
            text: text.clone(),
            research: research.clone(),
        };
        let stored = self.stored(vec![queued], reply).await?;
        Some(stored.map(|stored| {
            self.waiting.push_back(QueuedTurn {
                id,
                text,
                research,
                cancellation: Cancellation::default(),
            });
            self.publish(stored);
            id
        }))
    }

    fn hand_over_waiting(&mut self, already_handed_over: usize) -> Vec<String> {
        let (ids, texts): (Vec<_>, Vec<_>) = self
            .waiting
            .iter()
            .take_while(|turn| turn.may_join_running_turn())
            .skip(already_handed_over)
            .map(|turn| (turn.id, turn.text.clone()))
            .unzip();
        self.handed_over.extend(ids);
        texts
    }

    fn is_active(&self, id: Uuid) -> bool {
        self.active.as_ref().is_some_and(|active| active.id == id)
    }

    async fn promote(
        &mut self,
        active_id: Uuid,
        waiting: &WaitingTurn,
        reply: &mut FallibleReply<bool>,
    ) -> Option<anyhow::Result<bool>> {
        let chosen = match waiting {
            WaitingTurn::FirstWithText(text) => {
                self.waiting.front().filter(|turn| turn.text == *text)
            }
            WaitingTurn::WithId(id) => self
                .waiting
                .iter()
                .take_while(|turn| turn.may_join_running_turn())
                .find(|turn| turn.id == *id),
        };
        let chosen = chosen
            .filter(|turn| turn.may_join_running_turn() && self.is_active(active_id))
            .map(|turn| (turn.id, turn.text.clone()));
        let Some((id, text)) = chosen else {
            return Some(Ok(false));
        };
        let submitted = Event::PromptSubmitted {
            text,
            turn_id: Some(active_id),
            source_turn_id: Some(id),
            steered: true,
            research: None,
        };
        let stored = self.stored(vec![submitted], reply).await?;
        Some(stored.map(|stored| {
            self.waiting.retain(|turn| turn.id != id);
            self.publish(stored);
            true
        }))
    }

    async fn begin_next(
        &mut self,
        reply: &mut FallibleReply<Option<QueuedTurn>>,
    ) -> Option<anyhow::Result<Option<QueuedTurn>>> {
        let next = self.waiting.front().filter(|_| self.active.is_none());
        let Some(next) = next.cloned() else {
            return Some(Ok(None));
        };
        let submitted = Event::PromptSubmitted {
            text: next.text.clone(),
            turn_id: Some(next.id),
            source_turn_id: Some(next.id),
            steered: false,
            research: next.research.clone(),
        };
        let stored = self.stored(vec![submitted], reply).await?;
        Some(stored.map(|stored| {
            self.waiting.pop_front();
            self.waiting_before_start = self.waiting.iter().map(|turn| turn.id).collect();
            self.active = Some(next.clone());
            self.handed_over.clear();
            self.publish(stored);
            Some(next)
        }))
    }

    async fn finish(
        &mut self,
        id: Uuid,
        outcome: TurnOutcome,
        reason: Option<String>,
        reply: &mut FallibleReply<()>,
    ) -> Option<anyhow::Result<()>> {
        let active = self.active.as_ref().filter(|active| active.id == id);
        let Some(active) = active else {
            return Some(Err(anyhow!(t!(TURN_NOT_ACTIVE).to_string())));
        };
        let outcome = if active.cancellation.is_cancelled() {
            TurnOutcome::Cancelled
        } else {
            outcome
        };
        self.finishing = true;
        let stored = self.stored(vec![outcome.event(id, reason)], reply).await;
        self.finishing = false;
        Some(stored?.map(|stored| {
            self.active = None;
            self.publish(stored);
        }))
    }

    async fn cancel_active(
        &self,
        id: Uuid,
        origin: CancellationOrigin,
    ) -> anyhow::Result<Option<CancellationWrite>> {
        let running = self.active.as_ref().filter(|active| {
            active.id == id && !active.cancellation.is_cancelled() && !self.finishing
        });
        let Some(active) = running else {
            return Ok(None);
        };
        active.cancellation.cancel(origin);
        let requested = Event::PromptCancelRequested { turn_id: id };
        let written = self
            .store
            .start_append(self.session_id, vec![requested])
            .await?;
        let events = self.events.clone();
        Ok(Some(Box::pin(async move {
            let written = written.await?;
            for event in written.iter() {
                let _ = events.send(event.clone());
            }
            Ok(written)
        })))
    }

    async fn withdraw(
        &mut self,
        id: Uuid,
        reply: &mut FallibleReply<bool>,
    ) -> Option<anyhow::Result<bool>> {
        if self.handed_over.contains(&id) || !self.waiting.iter().any(|turn| turn.id == id) {
            return Some(Ok(false));
        }
        let discarded = Event::QueuedPromptDiscarded { turn_id: id };
        let stored = self.stored(vec![discarded], reply).await?;
        Some(stored.map(|stored| {
            self.waiting.retain(|turn| turn.id != id);
            self.publish(stored);
            true
        }))
    }

    async fn discard_waiting(
        &mut self,
        reply: &mut FallibleReply<()>,
    ) -> Option<anyhow::Result<()>> {
        let discarded: Vec<_> = self
            .waiting
            .iter()
            .map(|turn| Event::QueuedPromptDiscarded { turn_id: turn.id })
            .collect();
        if discarded.is_empty() {
            return Some(Ok(()));
        }
        let stored = self.stored(discarded, reply).await?;
        Some(stored.map(|stored| {
            self.waiting.clear();
            self.handed_over.clear();
            self.publish(stored);
        }))
    }
}

fn respond<T>(reply: Reply<T>, answer: Option<T>) {
    if let Some(answer) = answer {
        let _ = reply.send(answer);
    }
}
