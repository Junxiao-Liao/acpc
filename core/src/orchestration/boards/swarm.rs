use anyhow::ensure;
use rust_i18n::t;

use crate::orchestration::strings::{SWARM_NEEDS_TIERS, SWARM_USAGE};

pub const SWARM_COMMAND: &str = "/swarm";

pub fn is_swarm_command(text: &str) -> bool {
    task_of(text).is_some()
}

pub fn swarm_task(text: &str, has_workers: bool) -> anyhow::Result<Option<String>> {
    let Some(task) = task_of(text) else {
        return Ok(None);
    };
    ensure!(!task.is_empty(), t!(SWARM_USAGE).to_string());
    ensure!(has_workers, t!(SWARM_NEEDS_TIERS).to_string());
    Ok(Some(task.to_owned()))
}

fn task_of(text: &str) -> Option<&str> {
    let rest = text.trim().strip_prefix(SWARM_COMMAND)?;
    (rest.is_empty() || rest.starts_with(char::is_whitespace)).then(|| rest.trim())
}
