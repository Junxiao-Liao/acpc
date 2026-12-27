use std::ffi::OsString;
use std::fs::{File, TryLockError};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use anyhow::bail;
use rust_i18n::t;

use super::failures::retry_delay;
use super::strings::{DATABASE_STAYS_LOCKED, OLDER_VERSION_IS_RUNNING};

const LOCK_ATTEMPTS: u32 = 200;

pub(super) async fn keep_out_older_versions(database: &Path) -> anyhow::Result<File> {
    let lock = share_opening_lock(database).await?;
    forget_older_coordination(database)?;
    Ok(lock)
}

async fn share_opening_lock(database: &Path) -> anyhow::Result<File> {
    let lock = crate::private_fs::create_private_file(&beside(database, "-lock"))?;
    for attempt in 0..LOCK_ATTEMPTS {
        match lock.try_lock_shared() {
            Ok(()) => return Ok(lock),
            Err(TryLockError::WouldBlock) => tokio::time::sleep(retry_delay(attempt)).await,
            Err(TryLockError::Error(error)) => return Err(error.into()),
        }
    }
    bail!(t!(DATABASE_STAYS_LOCKED, path = database.display()).to_string())
}

fn forget_older_coordination(database: &Path) -> anyhow::Result<()> {
    let coordination = beside(database, "-tshm");
    let file = match File::options().read(true).write(true).open(&coordination) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    if is_used_by_a_program(&file)? {
        bail!(t!(OLDER_VERSION_IS_RUNNING, path = database.display()).to_string());
    }
    drop(file);
    match std::fs::remove_file(coordination) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

#[cfg(unix)]
fn is_used_by_a_program(coordination: &File) -> io::Result<bool> {
    use rustix::fs::{FlockOperation, fcntl_lock};

    match fcntl_lock(coordination, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => Ok(false),
        Err(error) => match error.kind() {
            ErrorKind::WouldBlock | ErrorKind::PermissionDenied => Ok(true),
            _ => Err(error.into()),
        },
    }
}

#[cfg(not(unix))]
fn is_used_by_a_program(coordination: &File) -> io::Result<bool> {
    match coordination.try_lock() {
        Ok(()) => Ok(false),
        Err(TryLockError::WouldBlock) => Ok(true),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

fn beside(database: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(database);
    name.push(suffix);
    PathBuf::from(name)
}
