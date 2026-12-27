use std::io::ErrorKind;
use std::path::Path;

use anyhow::{Context, anyhow};

use super::database::LocalEventStore;

impl LocalEventStore {
    pub async fn save_bridge_token(&self, token: &str) -> anyhow::Result<()> {
        let dir = self
            .data_dir()
            .ok_or_else(|| anyhow!("local data directory unavailable"))?
            .to_path_buf();
        let token = token.trim().to_owned();
        tokio::task::spawn_blocking(move || write_token_file(&dir, &token))
            .await
            .map_err(|_| anyhow!("bridge token write task failed"))?
    }

    pub async fn load_bridge_token(&self) -> anyhow::Result<Option<String>> {
        let Some(dir) = self.data_dir().map(std::path::Path::to_path_buf) else {
            return Ok(None);
        };
        tokio::task::spawn_blocking(move || read_token_file(&dir))
            .await
            .map_err(|_| anyhow!("bridge token read task failed"))?
    }

    pub async fn clear_bridge_token(&self) -> anyhow::Result<()> {
        let Some(dir) = self.data_dir().map(std::path::Path::to_path_buf) else {
            return Ok(());
        };
        tokio::task::spawn_blocking(move || {
            let path = dir.join("bridge_token");
            match std::fs::remove_file(&path) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
                Err(error) => Err(anyhow!("bridge token delete failed: {error}")),
            }
        })
        .await
        .map_err(|_| anyhow!("bridge token delete task failed"))?
    }
}

fn token_path(dir: &Path) -> std::path::PathBuf {
    dir.join("bridge_token")
}

fn write_token_file(dir: &Path, token: &str) -> anyhow::Result<()> {
    let path = token_path(dir);
    crate::private_fs::write_private_file(&path, token.as_bytes())
        .with_context(|| "bridge token write failed")?;
    Ok(())
}

fn read_token_file(dir: &Path) -> anyhow::Result<Option<String>> {
    let path = token_path(dir);
    match std::fs::read_to_string(&path) {
        Ok(contents) => {
            let trimmed = contents.trim().to_owned();
            Ok((!trimmed.is_empty()).then_some(trimmed))
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(anyhow!("bridge token read failed: {error}")),
    }
}
