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

impl WorkspaceLease {
    pub(crate) async fn clear_for_removal(&self) -> Result<(), ApiError> {
        match tokio::fs::remove_dir_all(&self.mount).await {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(unavailable()),
        }
        let Some(root) = self.mount.parent() else {
            return Err(unavailable());
        };
        let prefix = format!("{}-", self.chat);
        let mut entries = match tokio::fs::read_dir(root).await {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(_) => return Err(unavailable()),
        };
        while let Some(entry) = entries.next_entry().await.map_err(|_| unavailable())? {
            let name = entry.file_name();
            let removable = name
                .to_str()
                .is_some_and(|name| name.starts_with(&prefix) && name.ends_with(".cid"));
            if removable {
                match tokio::fs::remove_file(entry.path()).await {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(_) => return Err(unavailable()),
                }
            }
        }
        Ok(())
    }

    pub(crate) async fn finish_removal(self) -> Result<(), ApiError> {
        let WorkspaceLease {
            mount,
            chat,
            _lock: lock,
            ..
        } = self;
        let lock_path = mount
            .parent()
            .map(|root| root.join(format!("{chat}.lock")));
        drop(lock);
        let Some(lock_path) = lock_path else {
            return Err(unavailable());
        };
        match tokio::fs::remove_file(lock_path).await {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(unavailable()),
        }
    }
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
