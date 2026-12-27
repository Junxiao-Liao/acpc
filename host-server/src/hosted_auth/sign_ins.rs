use std::collections::{BTreeSet, HashMap};

use tokio::sync::watch;
use uuid::Uuid;

use super::state::SessionRecord;

#[derive(PartialEq, Eq)]
pub(super) enum LeftSignIns {
    None,
    Others,
}

#[derive(Default)]
pub(super) struct SignIns {
    ended: HashMap<Uuid, u64>,
    seen: HashMap<String, BTreeSet<(Uuid, u64)>>,
    watched: HashMap<Uuid, watch::Sender<()>>,
}

impl SignIns {
    pub(super) fn with_ended(ended: impl IntoIterator<Item = (Uuid, u64)>) -> Self {
        Self {
            ended: ended.into_iter().collect(),
            ..Self::default()
        }
    }

    pub(super) fn is_open(&self, record: &SessionRecord, now: u64) -> bool {
        record.expires_at > now && !self.ended.contains_key(&record.jti)
    }

    pub(super) fn recognise(&mut self, record: &SessionRecord, now: u64) -> bool {
        let open = self.is_open(record, now);
        if open {
            self.seen
                .entry(record.subject.clone())
                .or_default()
                .insert((record.jti, record.expires_at));
        }
        open
    }

    pub(super) fn end(&mut self, record: &SessionRecord, now: u64) -> LeftSignIns {
        self.ended.retain(|_, expires_at| *expires_at > now);
        self.ended.insert(record.jti, record.expires_at);
        self.watched.remove(&record.jti);
        self.seen.retain(|_, seen| {
            seen.retain(|(jti, expires_at)| *jti != record.jti && *expires_at > now);
            !seen.is_empty()
        });
        if self.seen.contains_key(&record.subject) {
            LeftSignIns::Others
        } else {
            LeftSignIns::None
        }
    }

    #[cfg(feature = "cloud-catalog")]
    pub(super) fn end_all_of(&mut self, subject: &str) {
        for (jti, expires_at) in self.seen.remove(subject).unwrap_or_default() {
            self.ended.insert(jti, expires_at);
            self.watched.remove(&jti);
        }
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
