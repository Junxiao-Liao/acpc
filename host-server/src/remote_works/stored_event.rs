use std::sync::Arc;

use acpc_protocol::events::SessionEvent;
use acpc_protocol::remote_work::BridgeClientMessage;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;
use serde_json::value::{RawValue, to_raw_value};
use uuid::Uuid;

use crate::hosted_stream::StreamedEvent;

#[derive(Clone)]
pub(crate) struct StoredEvent {
    seq: i64,
    encoded: Arc<RawValue>,
}

impl StoredEvent {
    pub(super) fn encode(event: &SessionEvent) -> serde_json::Result<Self> {
        Ok(Self {
            seq: event.seq,
            encoded: Arc::from(to_raw_value(event)?),
        })
    }

    pub(super) fn bytes(&self) -> usize {
        self.encoded.get().len()
    }

    pub(super) fn known(&self) -> Option<SessionEvent> {
        serde_json::from_str(self.encoded.get()).ok()
    }
}

impl StreamedEvent for StoredEvent {
    fn seq(&self) -> i64 {
        self.seq
    }

    fn encoded(&self) -> serde_json::Result<String> {
        Ok(self.encoded.get().to_owned())
    }
}

impl Serialize for StoredEvent {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.encoded.serialize(serializer)
    }
}

pub(crate) struct BridgedEvent {
    pub logical_session_id: Uuid,
    pub stored: StoredEvent,
    pub known: Option<SessionEvent>,
}

pub(super) enum BridgeInput {
    Event(BridgedEvent),
    Message(BridgeClientMessage),
    Unreadable,
}

#[derive(Deserialize)]
struct EventMessage<'a> {
    #[serde(borrow)]
    event: &'a RawValue,
}

#[derive(Deserialize)]
struct EventPlace {
    logical_session_id: Uuid,
    seq: i64,
}

impl BridgeInput {
    pub(super) fn read(text: &str) -> Self {
        read_event(text).map_or_else(
            |_| serde_json::from_str(text).map_or(Self::Unreadable, Self::Message),
            Self::Event,
        )
    }
}

fn read_event(text: &str) -> serde_json::Result<BridgedEvent> {
    let EventMessage { event } = serde_json::from_str(text)?;
    let EventPlace {
        logical_session_id,
        seq,
    } = serde_json::from_str(event.get())?;
    Ok(BridgedEvent {
        logical_session_id,
        known: serde_json::from_str(event.get()).ok(),
        stored: StoredEvent {
            seq,
            encoded: Arc::from(on_one_line(event)?),
        },
    })
}

fn on_one_line(event: &RawValue) -> serde_json::Result<Box<RawValue>> {
    if event.get().contains(['\n', '\r']) {
        to_raw_value(&serde_json::from_str::<Value>(event.get())?)
    } else {
        Ok(event.to_owned())
    }
}
