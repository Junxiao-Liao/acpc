use acpc_protocol::events::SessionEvent;
use acpc_protocol::orchestration::ResearchRequest;
use anyhow::{anyhow, ensure};
use rust_i18n::t;
use tokio::sync::{broadcast, mpsc, oneshot};
use uuid::Uuid;

use super::owner::{Change, Owner, Question, WaitingTurn};
use super::strings::{MESSAGE_TOO_LONG, QUEUE_CLOSED, QUEUED_PROMPT_WHITESPACE};
use super::{CancellationOrigin, QueuedTurn, TurnOutcome};
use crate::local_events::LocalEventStore;
use crate::research::continued_question;

const MESSAGE_LIMIT_MEBIBYTES: usize = 4;
const MESSAGE_LIMIT_BYTES: usize = MESSAGE_LIMIT_MEBIBYTES * 1024 * 1024;
const EVENT_CHANNEL_CAPACITY: usize = 64;

#[derive(Clone)]
pub struct TurnQueue {
    store: LocalEventStore,
    session_id: Uuid,
    questions: mpsc::UnboundedSender<Question>,
    changes: mpsc::UnboundedSender<Change>,
    events: broadcast::Sender<SessionEvent>,
}

impl TurnQueue {
    pub fn new(store: LocalEventStore, session_id: Uuid) -> Self {
        let (events, _) = broadcast::channel(EVENT_CHANNEL_CAPACITY);
        let (questions, asked) = mpsc::unbounded_channel();
        let (changes, requested) = mpsc::unbounded_channel();
        let owner = Owner::new(store.clone(), session_id, events.clone(), asked);
        tokio::spawn(owner.run(requested));
        Self {
            store,
            session_id,
            questions,
            changes,
            events,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<SessionEvent> {
        self.events.subscribe()
    }

    pub(crate) async fn is_idle(&self) -> bool {
        ask(&self.questions, Question::IsIdle).await.unwrap_or(true)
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
        let added = self.change(|reply| Change::Add(text, research, reply));
        self.store.unless_storage_fails(added).await
    }

    pub(crate) async fn message_waits_first(&self) -> bool {
        ask(&self.questions, Question::MessageWaitsFirst)
            .await
            .unwrap_or(false)
    }

    pub(crate) async fn hand_over_waiting(&self, already_handed_over: usize) -> Vec<String> {
        ask(&self.changes, |reply| {
            Change::HandOverWaiting(already_handed_over, reply)
        })
        .await
        .unwrap_or_default()
    }

    pub(crate) async fn promote_waiting_front(
        &self,
        active_id: Uuid,
        expected_text: &str,
    ) -> anyhow::Result<bool> {
        let first = WaitingTurn::FirstWithText(expected_text.to_owned());
        self.change(|reply| Change::Promote(active_id, first, reply))
            .await
    }

    pub(crate) async fn can_promote_waiting(&self, active_id: Uuid, id: Uuid) -> bool {
        ask(&self.questions, |reply| {
            Question::CanPromote(active_id, id, reply)
        })
        .await
        .unwrap_or(false)
    }

    pub(crate) async fn waiting_since_start(&self, active_id: Uuid) -> Vec<QueuedTurn> {
        ask(&self.questions, |reply| {
            Question::WaitingSinceStart(active_id, reply)
        })
        .await
        .unwrap_or_default()
    }

    pub(crate) async fn promote_waiting(&self, active_id: Uuid, id: Uuid) -> anyhow::Result<bool> {
        self.change(|reply| Change::Promote(active_id, WaitingTurn::WithId(id), reply))
            .await
    }

    pub async fn begin_next(&self) -> anyhow::Result<Option<QueuedTurn>> {
        self.change(Change::BeginNext).await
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
        self.change(|reply| Change::Finish(id, outcome, reason, reply))
            .await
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
        let cancelled = ask(&self.questions, |reply| {
            Question::CancelActive(id, origin, reply)
        });
        let Some(written) = cancelled.await?? else {
            return Ok(false);
        };
        self.store.see_written(written, |_| ()).await;
        Ok(true)
    }

    pub async fn withdraw(&self, id: Uuid) -> anyhow::Result<bool> {
        let withdrawn = self.change(|reply| Change::Withdraw(id, reply));
        self.store.unless_storage_fails(withdrawn).await
    }

    pub(crate) async fn cancel_active_turn(&self) {
        let _ = ask(&self.questions, Question::CancelForShutdown).await;
    }

    pub async fn discard_waiting(&self) -> anyhow::Result<()> {
        self.change(Change::DiscardWaiting).await
    }

    async fn change<T>(
        &self,
        change: impl FnOnce(oneshot::Sender<anyhow::Result<T>>) -> Change,
    ) -> anyhow::Result<T> {
        ask(&self.changes, change).await?
    }
}

async fn ask<Request, T>(
    owner: &mpsc::UnboundedSender<Request>,
    request: impl FnOnce(oneshot::Sender<T>) -> Request,
) -> anyhow::Result<T> {
    let (reply, answer) = oneshot::channel();
    let _ = owner.send(request(reply));
    answer
        .await
        .map_err(|_| anyhow!(t!(QUEUE_CLOSED).to_string()))
}
