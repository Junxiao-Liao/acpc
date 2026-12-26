use std::collections::{BTreeMap, BTreeSet, VecDeque};

use acpc_core::SparseState;
use acpc_protocol::events::{Event, SessionEvent};
use serde_json::{Value, json};
use uuid::Uuid;

use super::store::short_name;
use super::stored_event::{BridgedEvent, StoredEvent};
use crate::hosted_stream::StreamedEvent;

const SESSION_BYTES: usize = 64 * 1024 * 1024;
const STATE_BYTES: usize = 16 * 1024 * 1024;
const STATE_EVENTS: usize = 4096;
const PAGE_EVENTS: usize = 1000;
const PAGE_BYTES: usize = 8 * 1024 * 1024;
const REPLAYED_EVENTS: usize = 128;
const OPEN_DECISIONS: usize = 1000;

#[derive(Default)]
pub(super) struct BridgeHistory {
    events: VecDeque<StoredEvent>,
    bytes: usize,
    before_latest_page: usize,
    latest_page_bytes: usize,
    state: SparseState,
    state_bytes: BTreeMap<i64, usize>,
    open_decisions: Vec<OpenDecision>,
    pushed_decisions: BTreeSet<Uuid>,
    head: i64,
}

#[derive(Clone)]
pub(super) struct OpenDecision {
    pub id: Uuid,
    pub request: OpenRequest,
}

#[derive(Clone)]
pub(super) enum OpenRequest {
    Permission { origin: Option<String> },
    Form,
}

#[derive(serde::Serialize)]
pub(crate) struct BridgeSnapshot {
    pub version: u8,
    pub logical_session_id: Uuid,
    pub head: i64,
    pub floor: i64,
    pub oldest: i64,
    pub before: Option<i64>,
    pub state: Vec<SessionEvent>,
    pub events: Vec<StoredEvent>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum BridgeEventRejection {
    WrongSession,
    Duplicate,
    Gap,
    Replaced,
}

impl OpenDecision {
    pub(super) fn attention(&self) -> Value {
        match &self.request {
            OpenRequest::Permission { origin } => {
                json!({"decision_id": self.id, "type": "permission", "origin": origin})
            }
            OpenRequest::Form => json!({"decision_id": self.id, "type": "form"}),
        }
    }
}

impl BridgeHistory {
    pub(super) fn push(
        &mut self,
        event: &BridgedEvent,
        logical_session_id: Uuid,
    ) -> Result<(), BridgeEventRejection> {
        if event.logical_session_id != logical_session_id {
            return Err(BridgeEventRejection::WrongSession);
        }
        let seq = event.stored.seq();
        if seq <= self.head {
            return Err(BridgeEventRejection::Duplicate);
        }
        if seq != self.head + 1 {
            return Err(BridgeEventRejection::Gap);
        }
        if let Some(known) = &event.known {
            self.follow_decisions(&known.event);
        }
        self.head = seq;
        self.bytes += event.stored.bytes();
        self.latest_page_bytes += event.stored.bytes();
        self.events.push_back(event.stored.clone());
        while self.latest_page_is_full() {
            self.shorten_latest_page();
        }
        self.release(self.bytes().saturating_sub(SESSION_BYTES));
        Ok(())
    }

    pub(super) fn bytes(&self) -> usize {
        self.bytes + self.state_bytes.values().sum::<usize>()
    }

    pub(super) fn release(&mut self, wanted: usize) -> usize {
        let before = self.bytes();
        while before.saturating_sub(self.bytes()) < wanted && self.events.len() > 1 {
            self.drop_oldest();
        }
        before.saturating_sub(self.bytes())
    }

    pub(super) fn replay(&self, after_seq: i64) -> Vec<StoredEvent> {
        let start = self.index_of(after_seq.saturating_add(1));
        within_bytes(self.events.range(start..), REPLAYED_EVENTS)
    }

    pub(super) fn page(&self, logical_session_id: Uuid, before: Option<i64>) -> BridgeSnapshot {
        let end = before.map_or(self.events.len(), |before| self.index_of(before));
        let (state, events) = if before.is_none() {
            let latest = self.events.range(self.before_latest_page..);
            (self.state.events(), latest.cloned().collect())
        } else {
            let mut earlier = within_bytes(self.events.range(..end).rev(), PAGE_EVENTS);
            earlier.reverse();
            (Vec::new(), earlier)
        };
        let head = self.oldest() + place(end) - 1;
        BridgeSnapshot {
            version: 1,
            logical_session_id,
            head,
            floor: head + 1 - place(events.len()),
            oldest: self.oldest(),
            before,
            state,
            events,
        }
    }

    pub(super) fn head(&self) -> i64 {
        self.head
    }

    pub(super) fn open_decisions(&self) -> &[OpenDecision] {
        &self.open_decisions
    }

    pub(super) fn decisions_to_push(&mut self) -> Vec<OpenDecision> {
        let waiting = self
            .open_decisions
            .iter()
            .filter(|decision| !self.pushed_decisions.contains(&decision.id))
            .cloned()
            .collect();
        self.pushed_decisions = self
            .open_decisions
            .iter()
            .map(|decision| decision.id)
            .collect();
        waiting
    }

    fn oldest(&self) -> i64 {
        self.head + 1 - place(self.events.len())
    }

    fn index_of(&self, seq: i64) -> usize {
        usize::try_from(seq.saturating_sub(self.oldest()))
            .unwrap_or(0)
            .min(self.events.len())
    }

    fn latest_page_is_full(&self) -> bool {
        let events = self.events.len() - self.before_latest_page;
        events > PAGE_EVENTS || (events > 1 && self.latest_page_bytes > PAGE_BYTES)
    }

    fn shorten_latest_page(&mut self) {
        let Some(event) = self.events.get(self.before_latest_page).cloned() else {
            return;
        };
        self.before_latest_page += 1;
        self.latest_page_bytes -= event.bytes();
        let Some(known) = event.known() else {
            return;
        };
        self.remember(known);
    }

    fn remember(&mut self, known: SessionEvent) {
        let seq = known.seq;
        self.state.apply(known);
        if let Some(kept) = self.state.get(seq) {
            self.state_bytes.insert(seq, bytes_of(kept));
        }
        let state = &self.state;
        if self.state_bytes.len() > state.count() {
            self.state_bytes.retain(|seq, _| state.get(*seq).is_some());
        }
        while self.state_is_too_large() && self.state_bytes.pop_first().is_some() {
            self.state.keep_latest(self.state_bytes.len());
        }
    }

    fn state_is_too_large(&self) -> bool {
        self.state_bytes.len() > STATE_EVENTS
            || self.state_bytes.values().sum::<usize>() > STATE_BYTES
    }

    fn drop_oldest(&mut self) {
        if self.before_latest_page == 0 {
            self.shorten_latest_page();
        }
        if let Some(event) = self.events.pop_front() {
            self.bytes -= event.bytes();
            self.before_latest_page = self.before_latest_page.saturating_sub(1);
        }
    }

    fn follow_decisions(&mut self, event: &Event) {
        match event {
            Event::PermissionRequested { card } => self.open_decision(OpenDecision {
                id: card.decision_id,
                request: OpenRequest::Permission {
                    origin: card.origin.as_deref().map(|name| short_name(name, "")),
                },
            }),
            Event::ElicitationRequested { card } => self.open_decision(OpenDecision {
                id: card.decision_id,
                request: OpenRequest::Form,
            }),
            Event::PermissionResolved { decision_id, .. }
            | Event::PermissionWithdrawn { decision_id }
            | Event::ElicitationResolved { decision_id, .. } => {
                self.open_decisions
                    .retain(|decision| decision.id != *decision_id);
            }
            _ => {}
        }
    }

    fn open_decision(&mut self, decision: OpenDecision) {
        if self.open_decisions.len() == OPEN_DECISIONS {
            self.open_decisions.remove(0);
        }
        self.open_decisions.push(decision);
    }
}

fn within_bytes<'a>(
    events: impl Iterator<Item = &'a StoredEvent>,
    most_events: usize,
) -> Vec<StoredEvent> {
    events
        .take(most_events)
        .scan(0, |bytes, event| {
            let fits = *bytes == 0 || *bytes + event.bytes() <= PAGE_BYTES;
            *bytes += event.bytes();
            fits.then(|| event.clone())
        })
        .collect()
}

fn bytes_of(event: &SessionEvent) -> usize {
    StoredEvent::encode(event).map_or(0, |encoded| encoded.bytes())
}

fn place(index: usize) -> i64 {
    i64::try_from(index).unwrap_or(i64::MAX)
}
