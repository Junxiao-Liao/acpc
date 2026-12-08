use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{anyhow, ensure};
use serde::de::DeserializeOwned;
use tokio::io::AsyncReadExt;
use tokio::sync::Mutex;

use crate::registry::Registry;
use crate::registry_catalog::Catalog;
use crate::registry_document::{HarnessEntry, RegistryDocument};
use crate::registry_resolution::resolve_document;

const REGISTRY_SIZE_LIMIT: u64 = 1024 * 1024;
const CATALOG_SIZE_LIMIT: u64 = 8 * 1024 * 1024;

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
}
