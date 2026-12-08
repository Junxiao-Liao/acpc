use std::path::{Path, PathBuf};

use anyhow::{anyhow, ensure};
use serde::Deserialize;
use tokio::io::AsyncReadExt;

const CONFIG_LIMIT: u64 = 64 * 1024;
const ARGS_LIMIT: usize = 32 * 1024;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RuntimeConfig {
    pub podman: PathBuf,
    pub image: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[cfg(feature = "cloud-catalog")]
    pub workspace_root: Option<PathBuf>,
}

pub(super) async fn read(path: &Path) -> anyhow::Result<RuntimeConfig> {
    let file = tokio::fs::File::open(path)
        .await
        .map_err(|_| anyhow!("invalid hosted runtime configuration"))?;
    let metadata = file
        .metadata()
        .await
        .map_err(|_| anyhow!("invalid hosted runtime configuration"))?;
    ensure!(
        metadata.is_file() && metadata.len() <= CONFIG_LIMIT,
        "invalid hosted runtime configuration"
    );
    let mut bytes = Vec::new();
    file.take(CONFIG_LIMIT + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(|_| anyhow!("invalid hosted runtime configuration"))?;
    ensure!(
        bytes.len() as u64 <= CONFIG_LIMIT,
        "invalid hosted runtime configuration"
    );
    let mut config: RuntimeConfig = serde_json::from_slice(&bytes)
        .map_err(|_| anyhow!("invalid hosted runtime configuration"))?;
    validate(&mut config).await?;
    Ok(config)
}

async fn validate(config: &mut RuntimeConfig) -> anyhow::Result<()> {
    ensure!(
        config.podman.is_absolute(),
        "invalid hosted runtime configuration"
    );
    config.podman = tokio::fs::canonicalize(&config.podman)
        .await
        .map_err(|_| anyhow!("invalid hosted runtime configuration"))?;
    ensure!(
        tokio::fs::metadata(&config.podman)
            .await
            .map_err(|_| anyhow!("invalid hosted runtime configuration"))?
            .is_file(),
        "invalid hosted runtime configuration"
    );
    let Some(digest) = config.image.strip_prefix("sha256:") else {
        return Err(anyhow!("invalid hosted runtime configuration"));
    };
    ensure!(
        digest.len() == 64
            && digest
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
        "invalid hosted runtime configuration"
    );
    let command = Path::new(&config.command);
    ensure!(
        config.command.starts_with('/')
            && !config.command.ends_with('/')
            && command.file_name().is_some()
            && !config.command.chars().any(char::is_control),
        "invalid hosted runtime configuration"
    );
    let total = config.args.iter().try_fold(0_usize, |total, arg| {
        if arg.contains('\0') {
            None
        } else {
            Some(total + arg.len())
        }
    });
    ensure!(
        total.is_some_and(|total| total <= ARGS_LIMIT),
        "invalid hosted runtime configuration"
    );
    #[cfg(feature = "cloud-catalog")]
    if let Some(root) = &config.workspace_root {
        super::workspace::validate_root(root).await?;
    }
    Ok(())
}
