use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::Instant;
use tokio_util::sync::{CancellationToken, DropGuard};

use super::CountedAgent;
use super::health::{CandidateHealth, CoolingDown};
use super::queue::{QueuePlace, TurnQueue};
use crate::local_events::LocalEventStore;
use crate::orchestration::assignment::AssignmentFailure;
use crate::registry::ConcurrencyLimit;

const SAVED_LIMITS_CHECK: Duration = Duration::from_secs(2);

enum SlotMessage {
    Enter {
        agent: CountedAgent,
        reply: oneshot::Sender<(SlotTicket, Option<QueuedTurn>)>,
    },
    Resume {
        id: u64,
        reply: oneshot::Sender<Option<QueuedTurn>>,
    },
    Pause {
        id: u64,
    },
    Leave {
        id: u64,
    },
    SetLimits(Vec<ConcurrencyLimit>),
    Availability {
        agents: Vec<CountedAgent>,
        reply: oneshot::Sender<Vec<Availability>>,
    },
    ReportOutcome {
        agent: CountedAgent,
        started: Instant,
        failure: Option<AssignmentFailure>,
    },
    ReportRateLimitPause {
        id: u64,
        wait: Duration,
        reason: String,
    },
}

#[derive(Default)]
pub(crate) struct Availability {
    pub free_slots: Option<u32>,
    pub cooling_down: Option<CoolingDown>,
}

pub(crate) struct QueuedTurn {
    pub limit: ConcurrencyLimit,
    ready: oneshot::Receiver<()>,
}

impl QueuedTurn {
    pub(crate) async fn ready(self) {
        let _ = self.ready.await;
    }
}

impl From<QueuePlace> for QueuedTurn {
    fn from(place: QueuePlace) -> Self {
        Self {
            limit: place.limit,
            ready: place.ready,
        }
    }
}

pub(crate) struct SlotTicket {
    id: u64,
    messages: mpsc::UnboundedSender<SlotMessage>,
}

impl SlotTicket {
    pub(crate) fn pause(&self) {
        let _ = self.messages.send(SlotMessage::Pause { id: self.id });
    }

    pub(crate) fn leave(&self) {
        let _ = self.messages.send(SlotMessage::Leave { id: self.id });
    }

    pub(crate) fn report_rate_limit_pause(&self, wait: Duration, reason: String) {
        let _ = self.messages.send(SlotMessage::ReportRateLimitPause {
            id: self.id,
            wait,
            reason,
        });
    }

    pub(crate) async fn resume(&self) -> Option<QueuedTurn> {
        let (reply, answer) = oneshot::channel();
        let _ = self
            .messages
            .send(SlotMessage::Resume { id: self.id, reply });
        answer.await.ok().flatten()
    }
}

impl Drop for SlotTicket {
    fn drop(&mut self) {
        self.leave();
    }
}

#[derive(Clone)]
pub(crate) struct AgentSlots {
    messages: mpsc::UnboundedSender<SlotMessage>,
    _stop_following: Arc<DropGuard>,
}

impl AgentSlots {
    pub(crate) fn start(store: LocalEventStore) -> Self {
        let (messages, received) = mpsc::unbounded_channel();
        let stop = CancellationToken::new();
        let (agents_present, watched_agents) = watch::channel(false);
        tokio::spawn(serve_slots(messages.downgrade(), received, agents_present));
        tokio::spawn(follow_saved_limits(
            store,
            messages.downgrade(),
            watched_agents,
            stop.clone(),
        ));
        Self {
            messages,
            _stop_following: Arc::new(stop.drop_guard()),
        }
    }

    pub(crate) async fn read_saved_limits(&self, store: &LocalEventStore) {
        if let Ok(limits) = store.concurrency_limits().await {
            let _ = self.messages.send(SlotMessage::SetLimits(limits));
        }
    }

    pub(crate) async fn enter(
        &self,
        agent: CountedAgent,
    ) -> anyhow::Result<(SlotTicket, Option<QueuedTurn>)> {
        let (reply, answer) = oneshot::channel();
        let _ = self.messages.send(SlotMessage::Enter { agent, reply });
        Ok(answer.await?)
    }

    pub(crate) async fn availability(&self, agents: Vec<CountedAgent>) -> Vec<Availability> {
        let (reply, answer) = oneshot::channel();
        let _ = self
            .messages
            .send(SlotMessage::Availability { agents, reply });
        answer.await.unwrap_or_default()
    }

    pub(crate) async fn availability_of(&self, agent: CountedAgent) -> Availability {
        self.availability(vec![agent])
            .await
            .pop()
            .unwrap_or_default()
    }

    pub(crate) fn report_outcome(
        &self,
        agent: CountedAgent,
        started: Instant,
        failure: Option<AssignmentFailure>,
    ) {
        let _ = self.messages.send(SlotMessage::ReportOutcome {
            agent,
            started,
            failure,
        });
    }
}

async fn serve_slots(
    messages: mpsc::WeakUnboundedSender<SlotMessage>,
    mut received: mpsc::UnboundedReceiver<SlotMessage>,
    agents_present: watch::Sender<bool>,
) {
    let mut queue = TurnQueue::default();
    let mut health = CandidateHealth::default();
    while let Some(message) = received.recv().await {
        match message {
            SlotMessage::Enter { agent, reply } => {
                let (id, place) = queue.enter(agent);
                match messages.upgrade() {
                    Some(messages) => {
                        let ticket = SlotTicket { id, messages };
                        let _ = reply.send((ticket, place.map(QueuedTurn::from)));
                    }
                    None => queue.leave(id),
                }
            }
            SlotMessage::Resume { id, reply } => {
                let _ = reply.send(queue.resume(id).map(QueuedTurn::from));
            }
            SlotMessage::Pause { id } => queue.pause(id),
            SlotMessage::Leave { id } => queue.leave(id),
            SlotMessage::SetLimits(limits) => queue.set_limits(limits),
            SlotMessage::Availability { agents, reply } => {
                let now = Instant::now();
                let availability = agents.iter().map(|agent| Availability {
                    free_slots: queue.free_slots(agent),
                    cooling_down: health.cooling_down(agent, now),
                });
                let _ = reply.send(availability.collect());
            }
            SlotMessage::ReportOutcome {
                agent,
                started,
                failure,
            } => match failure {
                Some(failure) => health.record_failure(agent, failure, Instant::now()),
                None => health.record_success(&agent, started),
            },
            SlotMessage::ReportRateLimitPause { id, wait, reason } => {
                if let Some(agent) = queue.agent(id).cloned() {
                    health.record_rate_limit_pause(agent, wait, reason, Instant::now());
                }
            }
        }
        let present = !queue.is_empty();
        agents_present.send_if_modified(|known| std::mem::replace(known, present) != present);
    }
}

async fn follow_saved_limits(
    store: LocalEventStore,
    messages: mpsc::WeakUnboundedSender<SlotMessage>,
    mut agents_present: watch::Receiver<bool>,
    stop: CancellationToken,
) {
    let mut changes = store.watch();
    loop {
        tokio::select! {
            _ = stop.cancelled() => return,
            changed = changes.changed() => if changed.is_err() { return },
            present = next_check(&mut agents_present) => if present.is_err() { return },
        }
        if let Ok(limits) = store.concurrency_limits().await
            && let Some(messages) = messages.upgrade()
        {
            let _ = messages.send(SlotMessage::SetLimits(limits));
        }
    }
}

async fn next_check(
    agents_present: &mut watch::Receiver<bool>,
) -> Result<(), watch::error::RecvError> {
    agents_present.wait_for(|present| *present).await?;
    tokio::time::sleep(SAVED_LIMITS_CHECK).await;
    Ok(())
}
