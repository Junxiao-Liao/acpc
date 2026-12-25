use std::sync::Arc;

use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::{CancellationToken, DropGuard};

use super::CountedAgent;
use super::queue::{QueuePlace, TurnQueue};
use crate::local_events::LocalEventStore;
use crate::registry::ConcurrencyLimit;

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
    FreeSlots {
        agents: Vec<CountedAgent>,
        reply: oneshot::Sender<Vec<Option<u32>>>,
    },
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
        tokio::spawn(serve_slots(messages.downgrade(), received));
        tokio::spawn(follow_saved_limits(
            store,
            messages.downgrade(),
            stop.clone(),
        ));
        Self {
            messages,
            _stop_following: Arc::new(stop.drop_guard()),
        }
    }

    pub(crate) fn set_limits(&self, limits: Vec<ConcurrencyLimit>) {
        let _ = self.messages.send(SlotMessage::SetLimits(limits));
    }

    pub(crate) async fn enter(
        &self,
        agent: CountedAgent,
    ) -> anyhow::Result<(SlotTicket, Option<QueuedTurn>)> {
        let (reply, answer) = oneshot::channel();
        let _ = self.messages.send(SlotMessage::Enter { agent, reply });
        Ok(answer.await?)
    }

    pub(crate) async fn free_slots(&self, agents: Vec<CountedAgent>) -> Vec<Option<u32>> {
        let (reply, answer) = oneshot::channel();
        let _ = self.messages.send(SlotMessage::FreeSlots { agents, reply });
        answer.await.unwrap_or_default()
    }
}

async fn serve_slots(
    messages: mpsc::WeakUnboundedSender<SlotMessage>,
    mut received: mpsc::UnboundedReceiver<SlotMessage>,
) {
    let mut queue = TurnQueue::default();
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
            SlotMessage::FreeSlots { agents, reply } => {
                let _ = reply.send(agents.iter().map(|agent| queue.free_slots(agent)).collect());
            }
        }
    }
}

async fn follow_saved_limits(
    store: LocalEventStore,
    messages: mpsc::WeakUnboundedSender<SlotMessage>,
    stop: CancellationToken,
) {
    let mut changes = store.watch();
    loop {
        tokio::select! {
            _ = stop.cancelled() => return,
            changed = changes.changed() => if changed.is_err() { return },
        }
        if let Ok(settings) = store.load_settings().await
            && let Some(messages) = messages.upgrade()
        {
            let _ = messages.send(SlotMessage::SetLimits(settings.concurrency_limits));
        }
    }
}
