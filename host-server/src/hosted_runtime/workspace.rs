use std::fs::{File, OpenOptions, TryLockError};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use anyhow::ensure;
use axum::http::StatusCode;
use rust_i18n::t;
use uuid::Uuid;

use crate::ApiError;
use crate::hosted_runtime::strings::{
    INVALID_WORKSPACE_ROOT, WORKSPACE_BUSY, WORKSPACE_UNAVAILABLE,
};

pub(super) async fn validate_root(root: &Path) -> anyhow::Result<()> {
    let metadata = tokio::fs::symlink_metadata(root).await?;
    let canonical = tokio::fs::canonicalize(root).await?;
    ensure!(
        root.is_absolute()
            && canonical.as_os_str() == root.as_os_str()
            && metadata.is_dir()
            && metadata.permissions().mode() & 0o7777 == 0o700
            && root.to_str().is_some_and(|text| !text
                .chars()
                .any(|c| c == ',' || c == ':' || c == '\\' || c.is_control())),
        t!(INVALID_WORKSPACE_ROOT).to_string()
    );
    Ok(())
}

pub(crate) struct WorkspaceLease {
    pub(super) mount: PathBuf,
    pub(super) chat: Uuid,
    pub(super) cidfile: PathBuf,
    _lock: File,
}

pub(super) async fn acquire(root: PathBuf, chat: Uuid) -> Result<WorkspaceLease, ApiError> {
    tokio::task::spawn_blocking(move || open(&root, chat))
        .await
        .map_err(|_| unavailable())?
}

fn open(root: &Path, chat: Uuid) -> Result<WorkspaceLease, ApiError> {
    let lock_path = root.join(format!("{chat}.lock"));
    if let Ok(metadata) = std::fs::symlink_metadata(&lock_path)
        && (!metadata.is_file() || metadata.permissions().mode() & 0o7777 != 0o600)
    {
        return Err(unavailable());
    }
    let file = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .mode(0o600)
        .open(&lock_path)
        .map_err(|_| unavailable())?;
    match file.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => {
            return Err(ApiError(StatusCode::CONFLICT, WORKSPACE_BUSY));
        }
        Err(TryLockError::Error(_)) => return Err(unavailable()),
    }
    let mount = root.join(chat.to_string());
    match std::fs::DirBuilder::new().mode(0o700).create(&mount) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(_) => return Err(unavailable()),
    }
    let metadata = std::fs::symlink_metadata(&mount).map_err(|_| unavailable())?;
    if !metadata.is_dir() || metadata.permissions().mode() & 0o7777 != 0o700 {
        return Err(unavailable());
    }
    let cidfile = root.join(format!("{chat}-{}.cid", Uuid::new_v4()));
    Ok(WorkspaceLease {
        mount,
        chat,
        cidfile,
        _lock: file,
    })
}

fn unavailable() -> ApiError {
    ApiError(StatusCode::SERVICE_UNAVAILABLE, WORKSPACE_UNAVAILABLE)
}
