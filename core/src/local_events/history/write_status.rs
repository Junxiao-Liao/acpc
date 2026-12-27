use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use acpc_protocol::events::SessionEvent;
use tokio::sync::{broadcast, watch};
use uuid::Uuid;

const BROADCAST_CAPACITY: usize = 128;

pub(crate) struct WriteStatus {
    broadcasts: Mutex<BTreeMap<Uuid, broadcast::Sender<Arc<[SessionEvent]>>>>,
    failures: Mutex<BTreeMap<Uuid, watch::Sender<Option<String>>>>,
    storage_problem: watch::Sender<Option<String>>,
}

impl WriteStatus {
    pub(crate) fn new() -> Self {
        Self {
            broadcasts: Mutex::new(BTreeMap::new()),
            failures: Mutex::new(BTreeMap::new()),
            storage_problem: watch::Sender::new(None),
        }
    }

    pub(crate) fn broadcast_sender(
        &self,
        logical_session_id: Uuid,
    ) -> broadcast::Sender<Arc<[SessionEvent]>> {
        locked(&self.broadcasts)
            .entry(logical_session_id)
            .or_insert_with(|| broadcast::channel(BROADCAST_CAPACITY).0)
            .clone()
    }

    pub(crate) fn failure_watch(
        &self,
        logical_session_id: Uuid,
    ) -> watch::Receiver<Option<String>> {
        locked(&self.failures)
            .entry(logical_session_id)
            .or_default()
            .subscribe()
    }

    pub(crate) fn failure(&self, logical_session_id: Uuid) -> Option<String> {
        locked(&self.failures)
            .get(&logical_session_id)
            .and_then(|failure| failure.borrow().clone())
    }

    pub(super) fn fail(&self, logical_session_id: Uuid, message: &str) {
        locked(&self.failures)
            .entry(logical_session_id)
            .or_default()
            .send_if_modified(|failure| {
                let first = failure.is_none();
                failure.get_or_insert_with(|| message.to_owned());
                first
            });
    }

    pub(crate) fn forget_failure(&self, logical_session_id: Uuid) {
        if let Some(failure) = locked(&self.failures).get(&logical_session_id) {
            failure.send_if_modified(|failure| failure.take().is_some());
        }
    }

    pub(crate) fn storage_problem(&self) -> watch::Receiver<Option<String>> {
        self.storage_problem.subscribe()
    }

    pub(super) fn report_storage_problem(&self, message: String) {
        self.storage_problem.send_replace(Some(message));
    }

    pub(super) fn clear_storage_problem(&self) {
        self.storage_problem
            .send_if_modified(|problem| problem.take().is_some());
    }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
