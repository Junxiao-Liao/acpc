use std::collections::HashSet;
use std::fs::{DirBuilder, OpenOptions, TryLockError};
use std::path::Path;
use std::sync::{Arc, Mutex};

use uuid::Uuid;

use crate::db::{restrict_dir_mode, restrict_file_mode};

pub struct SessionLease {
    _lock: std::fs::File,
    id: Uuid,
    owners: Arc<Mutex<HashSet<Uuid>>>,
}

impl Drop for SessionLease {
    fn drop(&mut self) {
        self.owners
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&self.id);
    }
}

pub(super) fn try_claim(
    root: &Path,
    id: Uuid,
    owners: Arc<Mutex<HashSet<Uuid>>>,
) -> anyhow::Result<Option<SessionLease>> {
    let directory = root.join("session-leases");
    let mut builder = DirBuilder::new();
    builder.recursive(true);
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    restrict_dir_mode(&mut builder);
    restrict_file_mode(&mut options);
    builder.create(&directory)?;
    let file = options.open(directory.join(id.to_string()))?;
    match file.try_lock() {
        Ok(()) => {
            owners
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .insert(id);
            Ok(Some(SessionLease {
                _lock: file,
                id,
                owners,
            }))
        }
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}
