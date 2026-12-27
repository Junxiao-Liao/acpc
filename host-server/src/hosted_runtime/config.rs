use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[cfg(feature = "cloud-catalog")]
use anyhow::anyhow;
use anyhow::ensure;
#[cfg(feature = "cloud-catalog")]
use rust_i18n::t;
use serde::Deserialize;

use super::strings::{
    NAME, NOT_A_COMMAND, NOT_A_PROGRAM, NOT_AN_IMAGE_DIGEST, NOT_ENOUGH_MEMORY, NUL_CHARACTER,
    RESERVE_TOKENS, TOKENIZER, UNKNOWN_MODEL, UNKNOWN_TARGET,
};
#[cfg(feature = "cloud-catalog")]
use super::strings::{NO_DEFAULT_TARGET, TARGET_UNAVAILABLE};
use crate::agent_gateway::AgentAccess;
use crate::config_file::{self, invalid};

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
    pub access: AgentAccess,
    #[serde(default = "usual_memory_mb")]
    pub memory_mb: u64,
    pub agents_memory_mb: Option<u64>,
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
    #[serde(default)]
    pub access: AgentAccess,
    #[serde(default = "usual_memory_mb")]
    pub memory_mb: u64,
    pub models: BTreeMap<String, ModelBudget>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ModelBudget {
    pub tokenizer: String,
    pub context_tokens: usize,
    pub reserve_tokens: usize,
}

const LEAST_MEMORY_MB: u64 = 64;

const fn usual_memory_mb() -> u64 {
    1024
}

pub(super) async fn read(path: &Path) -> anyhow::Result<RuntimeConfig> {
    let mut config: RuntimeConfig = config_file::read(path).await?;
    config.podman = program(&config.podman).await?;
    validate_launch("", &config.image, &config.command, &config.args)?;
    config.access.check("access")?;
    validate_memory("memory_mb", config.memory_mb)?;
    for (name, target) in &config.targets {
        validate_target(name, target)?;
    }
    ensure!(
        config
            .default_target
            .as_ref()
            .is_none_or(|default| config.targets.contains_key(default)),
        invalid("default_target", UNKNOWN_TARGET)
    );
    validate_workspace_root(&config).await?;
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
        selected.image.clone_from(&target.image);
        selected.command.clone_from(&target.command);
        selected.args.clone_from(&target.args);
        selected.access.clone_from(&target.access);
        selected.memory_mb = target.memory_mb;
        selected
    }
}

async fn program(path: &Path) -> anyhow::Result<PathBuf> {
    let not_a_program = || invalid("podman", NOT_A_PROGRAM);
    ensure!(path.is_absolute(), not_a_program());
    let program = acpc_core::real_path::real_path(path)
        .await
        .map_err(|_| not_a_program())?;
    let metadata = tokio::fs::metadata(&program)
        .await
        .map_err(|_| not_a_program())?;
    ensure!(metadata.is_file(), not_a_program());
    Ok(program)
}

fn validate_memory(field: &str, memory_mb: u64) -> anyhow::Result<()> {
    ensure!(
        memory_mb >= LEAST_MEMORY_MB,
        invalid(field, NOT_ENOUGH_MEMORY)
    );
    Ok(())
}

fn validate_target(name: &str, target: &Target) -> anyhow::Result<()> {
    let field = format!("targets.{name}.");
    ensure!(is_name(name), invalid("targets", NAME));
    validate_launch(&field, &target.image, &target.command, &target.args)?;
    target.access.check(&format!("{field}access"))?;
    validate_memory(&format!("{field}memory_mb"), target.memory_mb)?;
    ensure!(
        target.models.contains_key(&target.default_model),
        invalid(&format!("{field}default_model"), UNKNOWN_MODEL)
    );
    for (model, budget) in &target.models {
        ensure!(is_name(model), invalid(&format!("{field}models"), NAME));
        let field = format!("{field}models.{model}.");
        ensure!(
            budget.context_tokens > budget.reserve_tokens,
            invalid(&format!("{field}reserve_tokens"), RESERVE_TOKENS)
        );
        ensure!(
            matches!(budget.tokenizer.as_str(), "cl100k_base" | "o200k_base"),
            invalid(&format!("{field}tokenizer"), TOKENIZER)
        );
    }
    Ok(())
}

fn is_name(name: &str) -> bool {
    !name.trim().is_empty() && !name.chars().any(char::is_control)
}

fn validate_launch(field: &str, image: &str, command: &str, args: &[String]) -> anyhow::Result<()> {
    ensure!(
        is_image_digest(image),
        invalid(&format!("{field}image"), NOT_AN_IMAGE_DIGEST)
    );
    ensure!(
        is_command(command),
        invalid(&format!("{field}command"), NOT_A_COMMAND)
    );
    match args.iter().position(|arg| arg.contains('\0')) {
        Some(index) => Err(invalid(&format!("{field}args[{index}]"), NUL_CHARACTER)),
        None => Ok(()),
    }
}

fn is_image_digest(image: &str) -> bool {
    image.strip_prefix("sha256:").is_some_and(|digest| {
        digest.len() == 64
            && digest
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

fn is_command(command: &str) -> bool {
    command.starts_with('/')
        && !command.ends_with('/')
        && Path::new(command).file_name().is_some()
        && !command.chars().any(char::is_control)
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
