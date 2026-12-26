use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use tokio_util::sync::CancellationToken;

const STREAMS_PER_OWNER: usize = 256;

#[derive(Clone, Default)]
pub(crate) struct OpenStreams(Arc<Mutex<BTreeMap<String, OwnerStreams>>>);

#[derive(Default)]
struct OwnerStreams {
    opened: u64,
    ends: BTreeMap<u64, CancellationToken>,
}

pub(crate) struct OpenStream {
    streams: OpenStreams,
    owner: String,
    number: u64,
    end: CancellationToken,
}

impl OpenStreams {
    pub(crate) fn open(&self, owner: &str) -> OpenStream {
        let end = CancellationToken::new();
        let mut owners = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let streams = owners.entry(owner.to_owned()).or_default();
        if streams.ends.len() == STREAMS_PER_OWNER
            && let Some((_, oldest)) = streams.ends.pop_first()
        {
            oldest.cancel();
        }
        streams.opened += 1;
        streams.ends.insert(streams.opened, end.clone());
        OpenStream {
            streams: self.clone(),
            owner: owner.to_owned(),
            number: streams.opened,
            end,
        }
    }
}

impl OpenStream {
    pub(crate) fn is_ended(&self) -> bool {
        self.end.is_cancelled()
    }

    pub(crate) async fn ended(&self) {
        self.end.cancelled().await;
    }
}

impl Drop for OpenStream {
    fn drop(&mut self) {
        let mut owners = self
            .streams
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(streams) = owners.get_mut(&self.owner) {
            streams.ends.remove(&self.number);
            if streams.ends.is_empty() {
                owners.remove(&self.owner);
            }
        }
    }
}
