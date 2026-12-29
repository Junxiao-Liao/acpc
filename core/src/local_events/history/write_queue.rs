use std::collections::{BTreeMap, VecDeque};
use std::io;
use std::sync::Arc;
use std::time::Duration;

use acpc_protocol::events::{Event, SessionEvent};
use tokio::sync::oneshot;
use tokio::time::Instant;
use uuid::Uuid;

use super::merge_updates::{comes_from_worker, is_followed_by_more, merge_later, sender_of};
use crate::local_events::database::EncodedEvent;

const COLLECTING_TIME: Duration = Duration::from_millis(8);
const COLLECTING_TIME_OF_WORKER_STREAMS: Duration = Duration::from_millis(500);
const COLLECTED_BYTES: usize = 64 * 1024;
const COLLECTED_EVENTS: usize = 16;

pub(crate) type Written = anyhow::Result<Arc<[SessionEvent]>>;

struct CollectedUpdate {
    event: Event,
    bytes: usize,
}

#[derive(Default)]
pub(super) struct Batch {
    collected: Vec<CollectedUpdate>,
    pub(super) events: Vec<EncodedEvent>,
    bytes: usize,
    reply: Option<oneshot::Sender<Written>>,
}

impl Batch {
    fn collect(&mut self, update: CollectedUpdate) -> Option<CollectedUpdate> {
        if self.is_closed() {
            return Some(update);
        }
        let sender = sender_of(&update.event);
        let mut waiting = self.collected.iter_mut().rev();
        let before = waiting.find(|before| sender_of(&before.event) == sender);
        if let Some(before) = before
            && merge_later(&mut before.event, &update.event)
        {
            let merged = encoded_bytes(&before.event);
            self.bytes = self.bytes.saturating_sub(before.bytes) + merged;
            before.bytes = merged;
            return None;
        }
        let has_room = self.collected.is_empty()
            || (self.collected.len() < COLLECTED_EVENTS
                && self.bytes + update.bytes <= COLLECTED_BYTES);
        if !has_room {
            return Some(update);
        }
        self.bytes += update.bytes;
        self.collected.push(update);
        None
    }

    fn is_closed(&self) -> bool {
        self.reply.is_some() || !self.events.is_empty()
    }

    fn is_full(&self) -> bool {
        self.collected.len() >= COLLECTED_EVENTS || self.bytes >= COLLECTED_BYTES
    }

    pub(super) fn encode(&mut self) -> anyhow::Result<()> {
        for update in std::mem::take(&mut self.collected) {
            self.events.push(EncodedEvent::new(update.event)?);
        }
        Ok(())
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

#[derive(Default)]
struct ByteCount(usize);

impl io::Write for ByteCount {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 += bytes.len();
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn encoded_bytes(event: &Event) -> usize {
    let mut count = ByteCount::default();
    let _ = serde_json::to_writer(&mut count, event);
    count.0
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
    pub(super) fn add_update(&mut self, logical_session_id: Uuid, event: Event) {
        let can_wait = comes_from_worker(&event, &logical_session_id.to_string())
            && is_followed_by_more(&event);
        let now = Instant::now();
        let due = if can_wait {
            now + COLLECTING_TIME_OF_WORKER_STREAMS
        } else {
            now + COLLECTING_TIME
        };
        let update = CollectedUpdate {
            bytes: encoded_bytes(&event),
            event,
        };
        let session = self.session(logical_session_id, due);
        session.due = session.due.min(due);
        let mut open = session.batches.pop_back().unwrap_or_default();
        let before = open.bytes;
        let refused = open.collect(update);
        let mut added = open.bytes.saturating_sub(before);
        let removed = before.saturating_sub(open.bytes);
        let is_full = open.is_full();
        session.batches.push_back(open);
        if let Some(update) = refused {
            let mut next = Batch::default();
            next.collect(update);
            added += next.bytes;
            session.batches.push_back(next);
        }
        if is_full || session.batches.len() > 1 {
            session.due = now;
        }
        self.bytes = (self.bytes + added).saturating_sub(removed);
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
            collected: Vec::new(),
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
