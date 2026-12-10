use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::{anyhow, ensure};
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use crate::registry::Registry;
use crate::registry_document::{HarnessEntry, RegistryDocument};
use crate::registry_resolution::resolve_document;

const REGISTRY_SIZE_LIMIT: u64 = 1024 * 1024;
const CATALOG_SIZE_LIMIT: u64 = 8 * 1024 * 1024;
const WATCH_INTERVAL: Duration = Duration::from_millis(500);

#[derive(Clone, PartialEq, Eq)]
struct FileFingerprint {
    len: u64,
    modified: Option<SystemTime>,
    digest: [u8; 32],
}

async fn fingerprint(path: &Path) -> Option<FileFingerprint> {
    let metadata = tokio::fs::metadata(path).await.ok()?;
    if !metadata.is_file() || metadata.len() > REGISTRY_SIZE_LIMIT {
        return None;
    }
    let bytes = tokio::fs::read(path).await.ok()?;
    let digest = Sha256::digest(&bytes).into();
    Some(FileFingerprint {
        len: metadata.len(),
        modified: metadata.modified().ok(),
        digest,
    })
}

pub async fn load_registry(path: &Path) -> anyhow::Result<Registry> {
    let document: RegistryDocument =
        read_json(path, REGISTRY_SIZE_LIMIT, "registry configuration").await?;
    let needs_catalog = document
        .harnesses
        .values()
        .any(|entry| matches!(entry, HarnessEntry::Registry { .. }));
    let catalog = if needs_catalog {
        let Some(catalog_path) = &document.catalog else {
            return Err(anyhow!("registry catalog is required"));
        };
        let catalog_path = if catalog_path.is_absolute() {
            catalog_path.clone()
        } else {
            path.parent().unwrap_or(Path::new("")).join(catalog_path)
        };
        Some(read_json(&catalog_path, CATALOG_SIZE_LIMIT, "registry catalog").await?)
    } else {
        None
    };
    resolve_document(path, document, catalog).await
}

async fn read_json<T: DeserializeOwned>(path: &Path, limit: u64, label: &str) -> anyhow::Result<T> {
    let file = tokio::fs::File::open(path)
        .await
        .map_err(|_| anyhow!("failed to open {label}"))?;
    ensure!(
        file.metadata().await?.is_file(),
        "{label} must be a regular file"
    );
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(|_| anyhow!("failed to read {label}"))?;
    ensure!(
        bytes.len() as u64 <= limit,
        "{label} exceeds the size limit"
    );
    serde_json::from_slice(&bytes).map_err(|error| {
        anyhow!(
            "failed to parse {} at line {}, column {}",
            label,
            error.line(),
            error.column()
        )
    })
}

pub struct RegistrySource {
    path: PathBuf,
    latest: Arc<Mutex<Arc<Registry>>>,
}

impl RegistrySource {
    pub async fn open(path: &Path) -> anyhow::Result<Self> {
        let registry = load_registry(path).await?;
        Ok(Self {
            path: path.to_owned(),
            latest: Arc::new(Mutex::new(Arc::new(registry))),
        })
    }

    pub async fn refresh(&self) -> anyhow::Result<Arc<Registry>> {
        let latest = Arc::clone(&self.latest);
        let mut current = latest.lock().await;
        let registry = Arc::new(load_registry(&self.path).await?);
        *current = Arc::clone(&registry);
        Ok(registry)
    }

    pub async fn snapshot(&self) -> Arc<Registry> {
        Arc::clone(&*self.latest.lock().await)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn start_watching(self: &Arc<Self>) -> CancellationToken {
        let cancel = CancellationToken::new();
        let watcher_cancel = cancel.clone();
        let source = Arc::clone(self);
        tokio::spawn(async move {
            let mut last = fingerprint(&source.path).await;
            let mut interval = tokio::time::interval(WATCH_INTERVAL);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            interval.tick().await;
            loop {
                tokio::select! {
                    _ = watcher_cancel.cancelled() => break,
                    _ = interval.tick() => {
                        let current = fingerprint(&source.path).await;
                        if current.is_some() && current != last {
                            last = current;
                            let _ = source.refresh().await;
                        }
                    }
                }
            }
        });
        cancel
    }
}
