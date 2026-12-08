use std::path::Path;

use anyhow::{Context, anyhow, ensure};
use tokio::io::AsyncReadExt;

use crate::registry::Registry;

const REGISTRY_SIZE_LIMIT: u64 = 1024 * 1024;

pub async fn load_registry(path: &Path) -> anyhow::Result<Registry> {
    let file = tokio::fs::File::open(path)
        .await
        .with_context(|| format!("failed to open registry at {}", path.display()))?;
    ensure!(
        file.metadata().await?.is_file(),
        "registry must be a regular file"
    );
    let mut bytes = Vec::new();
    file.take(REGISTRY_SIZE_LIMIT + 1)
        .read_to_end(&mut bytes)
        .await
        .with_context(|| format!("failed to read registry at {}", path.display()))?;
    ensure!(
        bytes.len() as u64 <= REGISTRY_SIZE_LIMIT,
        "registry exceeds the size limit"
    );
    serde_json::from_slice(&bytes).map_err(|error| {
        anyhow!(
            "failed to parse registry at line {}, column {}",
            error.line(),
            error.column()
        )
    })
}
