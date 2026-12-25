use std::collections::VecDeque;

use acpc_core::SparseState;
use acpc_protocol::events::SessionEvent;
use uuid::Uuid;

#[derive(Default)]
pub(super) struct BridgeHistory {
    events: VecDeque<SessionEvent>,
    state: SparseState,
    head: i64,
}

#[derive(serde::Serialize)]
pub(crate) struct BridgeSnapshot {
    pub version: u8,
    pub logical_session_id: Uuid,
    pub head: i64,
    pub floor: i64,
    pub state: Vec<SessionEvent>,
    pub events: Vec<SessionEvent>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum BridgeEventRejection {
    WrongSession,
    Duplicate,
    Gap,
    Replaced,
}

impl BridgeHistory {
    pub(super) fn push(
        &mut self,
        event: SessionEvent,
        logical_session_id: Uuid,
        retention: usize,
    ) -> Result<(), BridgeEventRejection> {
        if event.logical_session_id != logical_session_id {
            return Err(BridgeEventRejection::WrongSession);
        }
        if event.seq <= self.head {
            return Err(BridgeEventRejection::Duplicate);
        }
        if event.seq != self.head + 1 {
            return Err(BridgeEventRejection::Gap);
        }
        let seq = event.seq;
        self.events.push_back(event);
        while self.events.len() > retention {
            if let Some(evicted) = self.events.pop_front() {
                self.state.apply(evicted);
            }
        }
        self.state.keep_latest(retention);
        self.head = seq;
        Ok(())
    }

    pub(super) fn tail_after(&self, after_seq: i64, limit: usize) -> Vec<SessionEvent> {
        self.events
            .iter()
            .filter(|event| event.seq > after_seq)
            .take(limit)
            .cloned()
            .collect()
    }

    pub(super) fn snapshot(&self, logical_session_id: Uuid) -> BridgeSnapshot {
        BridgeSnapshot {
            version: 1,
            logical_session_id,
            head: self.head(),
            floor: self.floor(),
            state: self.state.events(),
            events: self.events.iter().cloned().collect(),
        }
    }

    pub(super) fn head(&self) -> i64 {
        self.head
    }

    fn floor(&self) -> i64 {
        self.events.front().map_or(1, |event| event.seq)
    }
}
