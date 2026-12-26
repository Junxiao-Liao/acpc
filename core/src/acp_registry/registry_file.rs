use std::collections::BTreeMap;
use std::env;

use serde::Deserialize;
use serde_json::Value;

use super::{CachedRegistryAgent, non_empty};
use crate::diagnostics::{LogFields, log_error};
use crate::registry::validate_harness_id;

#[derive(Deserialize)]
pub(super) struct WireRegistry {
    #[serde(default)]
    agents: Vec<Value>,
}

#[derive(Deserialize)]
struct WireAgent {
    id: String,
    name: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    repository: Option<String>,
    #[serde(default)]
    website: Option<String>,
    #[serde(default)]
    distribution: WireDistribution,
}

#[derive(Default, Deserialize)]
struct WireDistribution {
    #[serde(default)]
    npx: Option<WireRunner>,
    #[serde(default)]
    uvx: Option<WireRunner>,
    #[serde(default)]
    binary: BTreeMap<String, WireBinaryTarget>,
}

#[derive(Deserialize)]
struct WireRunner {
    package: String,
    #[serde(default)]
    args: Vec<String>,
}

#[derive(Deserialize)]
struct WireBinaryTarget {
    cmd: String,
    #[serde(default)]
    args: Vec<String>,
}

pub(super) fn usable_agents(registry: WireRegistry) -> Vec<CachedRegistryAgent> {
    registry
        .agents
        .into_iter()
        .filter_map(|value| {
            let id = value.get("id").and_then(Value::as_str).map(str::to_owned);
            let agent = usable_agent(value);
            if agent.is_none() {
                log_skipped_agent(id.as_deref().unwrap_or_default());
            }
            agent
        })
        .map(cached_agent)
        .collect()
}

fn cached_agent(agent: WireAgent) -> CachedRegistryAgent {
    let id = agent.id.trim().to_owned();
    let name = Some(agent.name.trim())
        .filter(|name| !name.is_empty())
        .unwrap_or(&id)
        .to_owned();
    let (binary_cmd, binary_args) = select_binary_target(&agent.distribution.binary);
    let (npx_package, npx_args) = package_of(agent.distribution.npx);
    let (uvx_package, uvx_args) = package_of(agent.distribution.uvx);
    CachedRegistryAgent {
        id,
        name,
        version: agent.version.trim().to_owned(),
        description: agent.description.trim().to_owned(),
        repository: clean_url(agent.repository),
        website: clean_url(agent.website),
        binary_cmd,
        binary_args,
        npx_package,
        npx_args,
        uvx_package,
        uvx_args,
        synced_at_ms: 0,
    }
}

fn package_of(runner: Option<WireRunner>) -> (Option<String>, Vec<String>) {
    runner
        .and_then(|runner| Some((Some(non_empty(&runner.package)?), runner.args)))
        .unwrap_or_default()
}

fn usable_agent(value: Value) -> Option<WireAgent> {
    serde_json::from_value::<WireAgent>(value)
        .ok()
        .filter(|agent| validate_harness_id(&agent.id).is_ok())
}

fn log_skipped_agent(id: &str) {
    log_error(
        "acp_registry",
        "agent_skipped",
        format!("registry entry '{id}' cannot be used"),
        &LogFields::new(),
    );
}

fn select_binary_target(
    targets: &BTreeMap<String, WireBinaryTarget>,
) -> (Option<String>, Vec<String>) {
    if targets.is_empty() {
        return (None, Vec::new());
    }
    let key = current_platform_key();
    if let Some(target) = targets.get(key) {
        return (non_empty(&target.cmd), target.args.clone());
    }
    (None, Vec::new())
}

fn current_platform_key() -> &'static str {
    match (env::consts::OS, env::consts::ARCH) {
        ("macos", "aarch64") => "darwin-aarch64",
        ("macos", "x86_64") => "darwin-x86_64",
        ("linux", "aarch64") => "linux-aarch64",
        ("linux", "x86_64") => "linux-x86_64",
        ("windows", "aarch64") => "windows-aarch64",
        ("windows", "x86_64") => "windows-x86_64",
        _ => "unknown",
    }
}

fn clean_url(value: Option<String>) -> Option<String> {
    value
        .map(|text| text.trim().to_owned())
        .filter(|text| text.starts_with("https://") || text.starts_with("http://"))
}
