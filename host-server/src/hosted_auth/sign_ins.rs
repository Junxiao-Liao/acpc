use std::collections::HashMap;

use tokio::sync::watch;
use uuid::Uuid;

use super::state::SessionRecord;

#[derive(Default)]
pub(super) struct SignIns {
    ended: HashMap<Uuid, u64>,
    watched: HashMap<Uuid, watch::Sender<()>>,
}

impl SignIns {
    pub(super) fn with_ended(ended: impl IntoIterator<Item = (Uuid, u64)>) -> Self {
        Self {
            ended: ended.into_iter().collect(),
            watched: HashMap::new(),
        }
    }

    pub(super) fn is_open(&self, record: &SessionRecord, now: u64) -> bool {
        record.expires_at > now && !self.ended.contains_key(&record.jti)
    }

    pub(super) fn end(&mut self, record: &SessionRecord, now: u64) {
        self.ended.retain(|_, expires_at| *expires_at > now);
        self.ended.insert(record.jti, record.expires_at);
        self.watched.remove(&record.jti);
    }

    pub(super) fn watch(
        &mut self,
        record: &SessionRecord,
        now: u64,
    ) -> Option<watch::Receiver<()>> {
        self.watched
            .retain(|_, sign_in| sign_in.receiver_count() > 0);
        self.is_open(record, now).then(|| {
            self.watched
                .entry(record.jti)
                .or_insert_with(|| watch::Sender::new(()))
                .subscribe()
        })
    }
}
