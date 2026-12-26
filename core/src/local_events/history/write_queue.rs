use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use acpc_protocol::events::SessionEvent;
use tokio::sync::oneshot;
use tokio::time::Instant;
use uuid::Uuid;

use crate::local_events::database::EncodedEvent;

const COLLECTING_TIME: Duration = Duration::from_millis(8);
const COLLECTED_BYTES: usize = 64 * 1024;
const COLLECTED_EVENTS: usize = 16;

pub(crate) type Written = anyhow::Result<Arc<[SessionEvent]>>;

#[derive(Default)]
pub(super) struct Batch {
    pub(super) events: Vec<EncodedEvent>,
    bytes: usize,
    reply: Option<oneshot::Sender<Written>>,
}

impl Batch {
    fn push(&mut self, event: EncodedEvent) {
        self.bytes += event.payload.len();
        self.events.push(event);
    }

    fn has_room_for(&self, event: &EncodedEvent) -> bool {
        self.reply.is_none()
            && self.events.len() < COLLECTED_EVENTS
            && self.bytes + event.payload.len() <= COLLECTED_BYTES
    }

    pub(super) fn abandoned(&self) -> bool {
        self.reply.as_ref().is_some_and(oneshot::Sender::is_closed)
    }

    pub(super) fn answer(self, written: Written) {
        if let Some(reply) = self.reply {
            let _ = reply.send(written);
        }
    }
}

struct SessionWrites {
    batches: VecDeque<Batch>,
    due: Instant,
}

#[derive(Default)]
pub(super) struct WriteQueue {
    sessions: BTreeMap<Uuid, SessionWrites>,
    bytes: usize,
}

impl WriteQueue {
    pub(super) fn add_update(&mut self, logical_session_id: Uuid, event: EncodedEvent) {
        self.bytes += event.payload.len();
        let session = self.session(logical_session_id, Instant::now() + COLLECTING_TIME);
        match session.batches.back_mut() {
            Some(batch) if batch.has_room_for(&event) => batch.push(event),
            _ => {
                let mut batch = Batch::default();
                batch.push(event);
                session.batches.push_back(batch);
            }
        }
        let full = session
            .batches
            .back()
            .is_some_and(|batch| batch.events.len() >= COLLECTED_EVENTS);
        if full || session.batches.len() > 1 {
            session.due = Instant::now();
        }
    }

    pub(super) fn add_boundary(
        &mut self,
        logical_session_id: Uuid,
        events: Vec<EncodedEvent>,
        reply: oneshot::Sender<Written>,
    ) {
        let bytes = events.iter().map(|event| event.payload.len()).sum();
        self.bytes += bytes;
        let now = Instant::now();
        let session = self.session(logical_session_id, now);
        session.due = now;
        session.batches.push_back(Batch {
            events,
            bytes,
            reply: Some(reply),
        });
    }

    fn session(&mut self, logical_session_id: Uuid, due: Instant) -> &mut SessionWrites {
        self.sessions
            .entry(logical_session_id)
            .or_insert_with(|| SessionWrites {
                batches: VecDeque::new(),
                due,
            })
    }

    pub(super) fn next_due(&self) -> Option<Instant> {
        self.sessions.values().map(|session| session.due).min()
    }

    pub(super) fn take_first(&mut self, everything: bool) -> Option<(Uuid, Batch)> {
        let now = Instant::now();
        let logical_session_id = self
            .sessions
            .iter()
            .find(|(_, session)| everything || session.due <= now)
            .map(|(id, _)| *id)?;
        let session = self.sessions.get_mut(&logical_session_id)?;
        let batch = session.batches.pop_front();
        if session.batches.is_empty() {
            self.sessions.remove(&logical_session_id);
        }
        let batch = batch?;
        self.bytes = self.bytes.saturating_sub(batch.bytes);
        Some((logical_session_id, batch))
    }

    pub(super) fn put_back(&mut self, logical_session_id: Uuid, batch: Batch) {
        self.bytes += batch.bytes;
        self.session(logical_session_id, Instant::now())
            .batches
            .push_front(batch);
    }

    pub(super) fn remove_session(&mut self, logical_session_id: Uuid) -> VecDeque<Batch> {
        let batches = self
            .sessions
            .remove(&logical_session_id)
            .map_or_default(|session| session.batches);
        let removed: usize = batches.iter().map(|batch| batch.bytes).sum();
        self.bytes = self.bytes.saturating_sub(removed);
        batches
    }

    pub(super) fn sessions(&self) -> Vec<Uuid> {
        self.sessions.keys().copied().collect()
    }

    pub(super) fn bytes(&self) -> usize {
        self.bytes
    }

    pub(super) fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }
}
