use std::collections::{BTreeMap, HashMap, HashSet};
use std::env;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, ensure};
use rust_i18n::t;
use serde::{Deserialize, Serialize};

use strings::{
    PATH_RESOLUTION_TASK_FAILED, REGISTRY_HTTP_FAILURE, REGISTRY_INVALID_JSON,
    REGISTRY_PAYLOAD_TOO_LARGE,
};

use crate::local_events::LocalEventStore;
use crate::registry::validate_harness_id;

mod strings;

pub const OFFICIAL_ACP_REGISTRY_URL: &str =
    "https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json";

const MAX_REGISTRY_BYTES: usize = 4 * 1024 * 1024;
const PATH_INDEX_TTL: Duration = Duration::from_secs(30);
type SharedPathIndexCache = OnceLock<Mutex<Option<(Instant, Arc<PathIndex>)>>>;
static PATH_INDEX_CACHE: SharedPathIndexCache = OnceLock::new();

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedRegistryAgent {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub repository: Option<String>,
    pub website: Option<String>,
    pub binary_cmd: Option<String>,
    pub binary_args: Vec<String>,
    pub npx_package: Option<String>,
    pub npx_args: Vec<String>,
    pub uvx_package: Option<String>,
    pub uvx_args: Vec<String>,
    pub synced_at_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RegistryResolution {
    LocalBinary {
        command: String,
        args: Vec<String>,
    },
    PackageRunner {
        runner: String,
        package: String,
        command: String,
        args: Vec<String>,
        runner_available: bool,
    },
    Unavailable {
        expected_binary: Option<String>,
        suggested_args: Vec<String>,
    },
}

impl RegistryResolution {
    pub fn sort_rank(&self) -> u8 {
        match self {
            Self::LocalBinary { .. } => 0,
            Self::PackageRunner {
                runner_available: true,
                ..
            } => 1,
            Self::PackageRunner {
                runner_available: false,
                ..
            } => 2,
            Self::Unavailable { .. } => 3,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryAgentCandidate {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub repository: Option<String>,
    pub website: Option<String>,
    pub resolution: RegistryResolution,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryCatalogSnapshot {
    pub synced_at_ms: Option<i64>,
    pub agents: Vec<RegistryAgentCandidate>,
}

#[derive(Deserialize)]
struct WireRegistry {
    #[serde(default)]
    agents: Vec<WireAgent>,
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

pub async fn sync_official_registry(
    store: &LocalEventStore,
) -> anyhow::Result<RegistryCatalogSnapshot> {
    invalidate_path_index();
    let url = registry_url();
    let client = shared_http_client()?;
    let response = client.get(&url).send().await?;
    if !response.status().is_success() {
        bail!(t!(REGISTRY_HTTP_FAILURE, status = response.status()).to_string());
    }
    let body = response.bytes().await?;
    ensure!(
        body.len() <= MAX_REGISTRY_BYTES,
        t!(REGISTRY_PAYLOAD_TOO_LARGE).to_string()
    );
    let parsed: WireRegistry = serde_json::from_slice(&body)
        .map_err(|error| anyhow!(t!(REGISTRY_INVALID_JSON, error = error).to_string()))?;
    let mut cached = Vec::new();
    for entry in parsed.agents {
        let id = entry.id.trim().to_owned();
        if id.is_empty() || validate_harness_id(&id).is_err() {
            continue;
        }
        let name = if entry.name.trim().is_empty() {
            id.clone()
        } else {
            entry.name.trim().to_owned()
        };
        let (binary_cmd, binary_args) = select_binary_target(&entry.distribution.binary);
        let (npx_package, npx_args) = match entry.distribution.npx {
            Some(spec) if !spec.package.trim().is_empty() => {
                (Some(spec.package.trim().to_owned()), spec.args)
            }
            _ => (None, Vec::new()),
        };
        let (uvx_package, uvx_args) = match entry.distribution.uvx {
            Some(spec) if !spec.package.trim().is_empty() => {
                (Some(spec.package.trim().to_owned()), spec.args)
            }
            _ => (None, Vec::new()),
        };
        cached.push(CachedRegistryAgent {
            id,
            name,
            version: entry.version.trim().to_owned(),
            description: entry.description.trim().to_owned(),
            repository: clean_url(entry.repository),
            website: clean_url(entry.website),
            binary_cmd,
            binary_args,
            npx_package,
            npx_args,
            uvx_package,
            uvx_args,
            synced_at_ms: 0,
        });
    }
    let synced_at_ms = store.replace_registry_cache(cached).await?;
    invalidate_path_index();
    let mut snapshot = cached_registry_catalog(store).await?;
    snapshot.synced_at_ms = Some(synced_at_ms);
    Ok(snapshot)
}

pub async fn cached_registry_catalog(
    store: &LocalEventStore,
) -> anyhow::Result<RegistryCatalogSnapshot> {
    let rows = store.list_registry_cache().await?;
    let synced_at_ms = rows.iter().map(|row| row.synced_at_ms).max();
    if rows.is_empty() {
        return Ok(RegistryCatalogSnapshot {
            synced_at_ms,
            agents: Vec::new(),
        });
    }
    let agents = tokio::task::spawn_blocking(move || {
        let index = cached_path_index();
        let has_npx = index.find("npx").is_some();
        let has_uvx = index.find("uvx").is_some();

        let mut agents: Vec<RegistryAgentCandidate> = rows
            .into_iter()
            .map(|agent| resolve_agent(agent, &index, has_npx, has_uvx))
            .collect();
        agents.sort_by(|a, b| {
            a.resolution
                .sort_rank()
                .cmp(&b.resolution.sort_rank())
                .then_with(|| a.id.cmp(&b.id))
        });
        agents
    })
    .await
    .map_err(|_| anyhow!(t!(PATH_RESOLUTION_TASK_FAILED).to_string()))?;
    Ok(RegistryCatalogSnapshot {
        synced_at_ms,
        agents,
    })
}

fn shared_http_client() -> anyhow::Result<&'static reqwest::Client> {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    if let Some(client) = CLIENT.get() {
        return Ok(client);
    }
    let built = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent(format!("acpc/{}", env!("CARGO_PKG_VERSION")))
        .build()?;
    Ok(CLIENT.get_or_init(|| built))
}

fn registry_url() -> String {
    env::var("ACPC_ACP_REGISTRY_URL")
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| OFFICIAL_ACP_REGISTRY_URL.to_owned())
}

fn resolve_agent(
    agent: CachedRegistryAgent,
    index: &PathIndex,
    has_npx: bool,
    has_uvx: bool,
) -> RegistryAgentCandidate {
    let resolution = if let Some(cmd) = agent.binary_cmd.as_deref()
        && let Some(bin_name) = binary_basename(cmd)
        && let Some(found) = index.find(&bin_name)
    {
        RegistryResolution::LocalBinary {
            command: path_to_string(found, &bin_name),
            args: agent.binary_args,
        }
    } else if let Some(pkg) = agent.npx_package.as_deref()
        && let Some(bin_name) = npm_package_binary_name(pkg)
        && let Some(found) = index.find(&bin_name)
    {
        RegistryResolution::LocalBinary {
            command: path_to_string(found, &bin_name),
            args: agent.npx_args,
        }
    } else if let Some(pkg) = agent.uvx_package.as_deref()
        && let Some(bin_name) = pypi_package_binary_name(pkg)
        && let Some(found) = index.find(&bin_name)
    {
        RegistryResolution::LocalBinary {
            command: path_to_string(found, &bin_name),
            args: agent.uvx_args,
        }
    } else if let Some(pkg) = agent.npx_package {
        let mut args = Vec::with_capacity(agent.npx_args.len() + 2);
        args.push("-y".to_owned());
        args.push(pkg.clone());
        args.extend(agent.npx_args);
        RegistryResolution::PackageRunner {
            runner: "npx".to_owned(),
            package: pkg,
            command: "npx".to_owned(),
            args,
            runner_available: has_npx,
        }
    } else if let Some(pkg) = agent.uvx_package {
        let mut args = Vec::with_capacity(agent.uvx_args.len() + 1);
        args.push(pkg.clone());
        args.extend(agent.uvx_args);
        RegistryResolution::PackageRunner {
            runner: "uvx".to_owned(),
            package: pkg,
            command: "uvx".to_owned(),
            args,
            runner_available: has_uvx,
        }
    } else {
        RegistryResolution::Unavailable {
            expected_binary: agent.binary_cmd.as_deref().and_then(binary_basename),
            suggested_args: agent.binary_args,
        }
    };

    RegistryAgentCandidate {
        id: agent.id,
        name: agent.name,
        version: agent.version,
        description: agent.description,
        repository: agent.repository,
        website: agent.website,
        resolution,
    }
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

fn binary_basename(cmd: &str) -> Option<String> {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return None;
    }
    let last = trimmed.rsplit(['/', '\\']).next()?;
    let stripped = last.strip_suffix(".exe").unwrap_or(last);
    if stripped.is_empty() || stripped == "." || stripped == ".." {
        return None;
    }
    Some(stripped.to_owned())
}

fn npm_package_binary_name(package: &str) -> Option<String> {
    let trimmed = package.trim();
    if trimmed.is_empty() {
        return None;
    }
    let without_scope = if let Some(rest) = trimmed.strip_prefix('@') {
        rest.split_once('/')?.1
    } else {
        trimmed
    };
    let name = without_scope.split('@').next()?.trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_owned())
    }
}

fn pypi_package_binary_name(package: &str) -> Option<String> {
    let trimmed = package.trim();
    if trimmed.is_empty() {
        return None;
    }
    let name = trimmed
        .split(['=', '<', '>', '~', '!', '@', '['])
        .next()?
        .trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_owned())
    }
}

fn clean_url(value: Option<String>) -> Option<String> {
    value
        .map(|text| text.trim().to_owned())
        .filter(|text| text.starts_with("https://") || text.starts_with("http://"))
}

fn non_empty(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn path_to_string(path: PathBuf, fallback: &str) -> String {
    path.to_str()
        .map(str::to_owned)
        .unwrap_or_else(|| fallback.to_owned())
}

#[derive(Clone)]
struct PathIndex {
    entries: HashMap<OsString, (usize, PathBuf)>,
}

impl PathIndex {
    fn scan() -> Self {
        let mut entries = HashMap::new();
        let mut seen = HashSet::new();
        let paths = env::var_os("PATH")
            .map(|value| env::split_paths(&value).collect::<Vec<_>>())
            .unwrap_or_default();
        let mut dir_index = 0usize;
        for raw_dir in paths {
            let directory = if raw_dir.as_os_str().is_empty() {
                PathBuf::from(".")
            } else {
                raw_dir
            };
            if !seen.insert(directory.clone()) || !directory.is_dir() {
                continue;
            }
            let Ok(read_dir) = std::fs::read_dir(&directory) else {
                continue;
            };
            for entry in read_dir.flatten() {
                entries
                    .entry(index_key(&entry.file_name()))
                    .or_insert_with(|| (dir_index, entry.path()));
            }
            dir_index += 1;
        }
        Self { entries }
    }

    fn find(&self, binary: &str) -> Option<PathBuf> {
        #[cfg(windows)]
        {
            let candidates = [
                binary.to_owned(),
                format!("{binary}.exe"),
                format!("{binary}.cmd"),
                format!("{binary}.bat"),
            ];
            candidates
                .iter()
                .enumerate()
                .filter_map(|(extension_rank, candidate)| {
                    self.entries
                        .get(&index_key(OsStr::new(candidate)))
                        .filter(|(_, path)| is_executable(path))
                        .map(|(dir_rank, path)| (*dir_rank, extension_rank, path.clone()))
                })
                .min_by_key(|(dir_rank, extension_rank, _)| (*dir_rank, *extension_rank))
                .map(|(_, _, path)| path)
        }
        #[cfg(not(windows))]
        {
            let (_, path) = self.entries.get(&index_key(OsStr::new(binary)))?;
            is_executable(path).then(|| path.clone())
        }
    }
}

#[cfg(windows)]
fn index_key(name: &OsStr) -> OsString {
    name.to_string_lossy().to_lowercase().into()
}

#[cfg(not(windows))]
fn index_key(name: &OsStr) -> OsString {
    name.to_os_string()
}

fn cached_path_index() -> Arc<PathIndex> {
    let cache = PATH_INDEX_CACHE.get_or_init(|| Mutex::new(None));
    let now = Instant::now();
    {
        let guard = cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((created, index)) = guard.as_ref()
            && now.duration_since(*created) < PATH_INDEX_TTL
        {
            return index.clone();
        }
    }
    let scanned = Arc::new(PathIndex::scan());
    let mut guard = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *guard = Some((now, scanned.clone()));
    scanned
}

fn invalidate_path_index() {
    if let Some(cache) = PATH_INDEX_CACHE.get() {
        cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
    }
}

fn is_executable(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        metadata.is_file()
    }
}
