use std::collections::HashSet;
use std::fs::{DirBuilder, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use uuid::Uuid;

use crate::db::{restrict_dir_mode, restrict_file_mode};

pub struct SessionLease {
    lock: Option<std::fs::File>,
    path: PathBuf,
    id: Uuid,
    owners: Arc<Mutex<HashSet<Uuid>>>,
}

impl Drop for SessionLease {
    fn drop(&mut self) {
        if let Some(lock) = self.lock.take() {
            drop(lock);
        }
        match std::fs::remove_file(&self.path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => {}
        }
        self.owners
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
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
    let path = directory.join(id.to_string());
    let file = options.open(&path)?;
    let mut owned = owners
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if owned.contains(&id) {
        return Ok(None);
    }
    match file.try_lock() {
        Ok(()) => {
            owned.insert(id);
            drop(owned);
            Ok(Some(SessionLease {
                lock: Some(file),
                path,
                id,
                owners,
            }))
        }
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

pub(super) fn remove_if_unlocked(path: &Path) {
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return;
    };
    if !metadata.is_file() {
        return;
    }
    let Ok(file) = OpenOptions::new().read(true).write(true).open(path) else {
        return;
    };
    if file.try_lock().is_ok() {
        drop(file);
        let _ = std::fs::remove_file(path);
    }
}
