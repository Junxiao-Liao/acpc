use std::fs::{DirBuilder, OpenOptions, TryLockError};
use std::path::Path;

use uuid::Uuid;

use super::path::restrict_modes;

pub struct SessionLease {
    _lock: std::fs::File,
}

pub(super) fn try_claim(root: &Path, id: Uuid) -> anyhow::Result<Option<SessionLease>> {
    let directory = root.join("session-leases");
    let mut builder = DirBuilder::new();
    builder.recursive(true);
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    restrict_modes(&mut builder, &mut options);
    builder.create(&directory)?;
    let file = options.open(directory.join(id.to_string()))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(SessionLease { _lock: file })),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}
