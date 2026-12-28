use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::ensure;
use serde::Deserialize;

use super::strings::{
    NAME, NOT_A_COMMAND, NOT_A_PROGRAM, NOT_AN_IMAGE_DIGEST, NOT_ENOUGH_MEMORY, NUL_CHARACTER,
    RESERVE_TOKENS, TOKENIZER, UNKNOWN_HARNESS, UNKNOWN_MODEL,
};
use super::target::Target;
use crate::config_file::{self, invalid};
use crate::harnesses::HarnessList;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AgentSettings {
    #[serde(default = "usual_podman")]
    pub podman: PathBuf,
    pub folder: PathBuf,
    #[serde(default = "usual_harnesses")]
    pub harnesses: Vec<String>,
    pub default_harness: Option<String>,
    pub harness_list: Option<PathBuf>,
    #[serde(default)]
    pub own_harnesses: BTreeMap<String, Target>,
    #[serde(default = "usual_image")]
    pub base_image: String,
    pub agents_memory_mb: Option<u64>,
}

const LEAST_MEMORY_MB: u64 = 64;

fn usual_podman() -> PathBuf {
    PathBuf::from("/usr/bin/podman")
}

fn usual_harnesses() -> Vec<String> {
    vec!["lh".to_owned()]
}

fn usual_image() -> String {
    "docker.io/library/buildpack-deps:trixie-curl".to_owned()
}

impl AgentSettings {
    pub(crate) async fn harness_list(&self) -> anyhow::Result<HarnessList> {
        let mut list = HarnessList::open(self.harness_list.as_deref(), &self.harnesses).await?;
        list.own.clone_from(&self.own_harnesses);
        list.order = self
            .default_harness
            .iter()
            .chain(&self.harnesses)
            .chain(self.own_harnesses.keys())
            .cloned()
            .collect();
        Ok(list)
    }

    pub(super) fn workspaces(&self) -> PathBuf {
        self.folder.join("workspaces")
    }

    pub(super) fn temporary(&self) -> PathBuf {
        self.folder.join("temporary")
    }
}

pub(super) async fn read(path: &Path) -> anyhow::Result<AgentSettings> {
    let mut settings: AgentSettings = config_file::read(path).await?;
    settings.podman = program(&settings.podman).await?;
    for (name, target) in &settings.own_harnesses {
        validate_target(name, target)?;
    }
    let is_known = |name: &String| {
        settings.own_harnesses.contains_key(name) || settings.harnesses.contains(name)
    };
    ensure!(
        settings.default_harness.as_ref().is_none_or(is_known),
        invalid("default_harness", UNKNOWN_HARNESS)
    );
    super::workspace::validate_root(&settings.folder).await?;
    for folder in [settings.workspaces(), settings.temporary()] {
        acpc_core::private_fs::create_private_dir_all(&folder)?;
    }
    Ok(settings)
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
    let field = format!("own_harnesses.{name}.");
    ensure!(is_name(name), invalid("own_harnesses", NAME));
    validate_launch(&field, &target.image, &target.command, &target.args)?;
    target.access.check(&format!("{field}access"))?;
    validate_memory(&format!("{field}memory_mb"), target.memory_mb)?;
    ensure!(
        target.models.is_empty() || target.models.contains_key(&target.default_model),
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
