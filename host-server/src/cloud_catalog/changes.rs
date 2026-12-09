use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use tokio::sync::watch;

#[derive(Clone, Default)]
pub(super) struct CatalogChanges(Arc<Mutex<BTreeMap<String, watch::Sender<()>>>>);

impl CatalogChanges {
    pub(super) fn watch(&self, owner: &str) -> watch::Receiver<()> {
        let mut owners = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        owners.retain(|_, changes| changes.receiver_count() != 0);
        owners
            .entry(owner.to_owned())
            .or_insert_with(|| watch::channel(()).0)
            .subscribe()
    }

    pub(super) fn notify(&self, owner: &str) {
        let owners = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(changes) = owners.get(owner) {
            changes.send_replace(());
        }
    }
}
