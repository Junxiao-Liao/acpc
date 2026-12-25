use std::ffi::OsString;
use std::fs::{File, TryLockError};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::bail;
use rust_i18n::t;

use super::open::retry_delay;
use super::strings::DATABASE_STAYS_LOCKED;

const LOCK_ATTEMPTS: u32 = 200;

pub(super) async fn lock_opening(database: &Path) -> anyhow::Result<File> {
    let lock = crate::private_fs::create_private_file(&beside(database, "-lock"))?;
    for attempt in 0..LOCK_ATTEMPTS {
        match lock.try_lock() {
            Ok(()) => return Ok(lock),
            Err(TryLockError::WouldBlock) => tokio::time::sleep(retry_delay(attempt)).await,
            Err(TryLockError::Error(error)) => return Err(error.into()),
        }
    }
    bail!(t!(DATABASE_STAYS_LOCKED, path = database.display()).to_string())
}

pub(super) fn forget_outdated_coordination(database: &Path) -> io::Result<()> {
    let coordination = beside(database, "-tshm");
    let started = UNIX_EPOCH + Duration::from_secs(sysinfo::System::boot_time());
    let outdated = match modified(&beside(database, "-wal"))? {
        Some(wal) => wal < started && modified(&coordination)?.is_some_and(|time| time < started),
        None => true,
    };
    if !outdated {
        return Ok(());
    }
    match std::fs::remove_file(coordination) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn modified(path: &Path) -> io::Result<Option<SystemTime>> {
    match std::fs::metadata(path) {
        Ok(metadata) => metadata.modified().map(Some),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn beside(database: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(database);
    name.push(suffix);
    PathBuf::from(name)
}
