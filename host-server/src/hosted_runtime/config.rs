use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, ensure};
use rust_i18n::t;
use serde::Deserialize;
use tokio::io::AsyncReadExt;

use super::strings::INVALID_CONFIGURATION;
#[cfg(feature = "cloud-catalog")]
use super::strings::{NO_DEFAULT_TARGET, TARGET_UNAVAILABLE};

const CONFIG_LIMIT: u64 = 64 * 1024;
const ARGS_LIMIT: usize = 32 * 1024;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RuntimeConfig {
    pub podman: PathBuf,
    pub image: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub default_target: Option<String>,
    #[serde(default)]
    pub targets: BTreeMap<String, Target>,
    #[cfg(feature = "cloud-catalog")]
    pub workspace_root: Option<PathBuf>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Target {
    pub image: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    pub default_model: String,
    pub models: BTreeMap<String, ModelBudget>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ModelBudget {
    pub tokenizer: String,
    pub context_tokens: usize,
    pub reserve_tokens: usize,
}

pub(super) async fn read(path: &Path) -> anyhow::Result<RuntimeConfig> {
    let file = tokio::fs::File::open(path)
        .await
        .map_err(|_| anyhow!(t!(INVALID_CONFIGURATION).to_string()))?;
    let metadata = file
        .metadata()
        .await
        .map_err(|_| anyhow!(t!(INVALID_CONFIGURATION).to_string()))?;
    ensure!(
        metadata.is_file() && metadata.len() <= CONFIG_LIMIT,
        t!(INVALID_CONFIGURATION).to_string()
    );
    let mut bytes = Vec::new();
    file.take(CONFIG_LIMIT + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(|_| anyhow!(t!(INVALID_CONFIGURATION).to_string()))?;
    ensure!(
        bytes.len() as u64 <= CONFIG_LIMIT,
        t!(INVALID_CONFIGURATION).to_string()
    );
    let mut config: RuntimeConfig = serde_json::from_slice(&bytes)
        .map_err(|_| anyhow!(t!(INVALID_CONFIGURATION).to_string()))?;
    validate(&mut config).await?;
    Ok(config)
}

impl RuntimeConfig {
    #[cfg(feature = "cloud-catalog")]
    pub(crate) fn target(&self, name: Option<&str>) -> anyhow::Result<(&str, &Target)> {
        let name = match name {
            Some(name) => name,
            None => self
                .default_target
                .as_deref()
                .ok_or_else(|| anyhow!(t!(NO_DEFAULT_TARGET).to_string()))?,
        };
        self.targets
            .get_key_value(name)
            .map(|(name, target)| (name.as_str(), target))
            .ok_or_else(|| anyhow!(t!(TARGET_UNAVAILABLE).to_string()))
    }

    #[cfg(feature = "cloud-catalog")]
    pub(crate) fn has_targets(&self) -> bool {
        !self.targets.is_empty()
    }

    #[cfg(feature = "cloud-catalog")]
    pub(crate) fn target_names(&self) -> Vec<String> {
        self.targets.keys().cloned().collect()
    }

    pub(crate) fn legacy(&self) -> Self {
        let mut legacy = self.clone();
        legacy.targets.clear();
        legacy.default_target = None;
        legacy
    }

    #[cfg(feature = "cloud-catalog")]
    pub(crate) fn with_target(&self, target: &Target) -> Self {
        let mut selected = self.clone();
        selected.image = target.image.clone();
        selected.command = target.command.clone();
        selected.args = target.args.clone();
        selected
    }
}

async fn validate(config: &mut RuntimeConfig) -> anyhow::Result<()> {
    ensure!(
        config.podman.is_absolute(),
        t!(INVALID_CONFIGURATION).to_string()
    );
    config.podman = tokio::fs::canonicalize(&config.podman)
        .await
        .map_err(|_| anyhow!(t!(INVALID_CONFIGURATION).to_string()))?;
    ensure!(
        tokio::fs::metadata(&config.podman)
            .await
            .map_err(|_| anyhow!(t!(INVALID_CONFIGURATION).to_string()))?
            .is_file(),
        t!(INVALID_CONFIGURATION).to_string()
    );
    validate_image(&config.image)?;
    validate_command(&config.command)?;
    validate_args(&config.args)?;
    for (name, target) in &config.targets {
        ensure!(
            !name.trim().is_empty() && name.len() <= 120 && !name.chars().any(char::is_control),
            t!(INVALID_CONFIGURATION).to_string()
        );
        validate_image(&target.image)?;
        validate_command(&target.command)?;
        validate_args(&target.args)?;
        ensure!(
            target.models.contains_key(&target.default_model),
            t!(INVALID_CONFIGURATION).to_string()
        );
        for (model, budget) in &target.models {
            ensure!(
                !model.trim().is_empty()
                    && model.len() <= 120
                    && !model.chars().any(char::is_control)
                    && budget.context_tokens > budget.reserve_tokens
                    && matches!(budget.tokenizer.as_str(), "cl100k_base" | "o200k_base"),
                t!(INVALID_CONFIGURATION).to_string()
            );
        }
    }
    if let Some(default) = &config.default_target {
        ensure!(
            config.targets.contains_key(default),
            t!(INVALID_CONFIGURATION).to_string()
        );
    }
    validate_workspace_root(config).await?;
    Ok(())
}

#[cfg(feature = "cloud-catalog")]
async fn validate_workspace_root(config: &RuntimeConfig) -> anyhow::Result<()> {
    if let Some(root) = &config.workspace_root {
        super::workspace::validate_root(root).await?;
    }
    Ok(())
}

#[cfg(not(feature = "cloud-catalog"))]
async fn validate_workspace_root(_: &RuntimeConfig) -> anyhow::Result<()> {
    Ok(())
}

fn validate_image(image: &str) -> anyhow::Result<()> {
    let Some(digest) = image.strip_prefix("sha256:") else {
        return Err(anyhow!(t!(INVALID_CONFIGURATION).to_string()));
    };
    ensure!(
        digest.len() == 64
            && digest
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
        t!(INVALID_CONFIGURATION).to_string()
    );
    Ok(())
}

fn validate_command(command: &str) -> anyhow::Result<()> {
    let path = Path::new(command);
    ensure!(
        command.starts_with('/')
            && !command.ends_with('/')
            && path.file_name().is_some()
            && !command.chars().any(char::is_control),
        t!(INVALID_CONFIGURATION).to_string()
    );
    Ok(())
}

fn validate_args(args: &[String]) -> anyhow::Result<()> {
    let total = args.iter().try_fold(0_usize, |total, arg| {
        if arg.contains('\0') {
            None
        } else {
            Some(total + arg.len())
        }
    });
    ensure!(
        total.is_some_and(|total| total <= ARGS_LIMIT),
        t!(INVALID_CONFIGURATION).to_string()
    );
    Ok(())
}
