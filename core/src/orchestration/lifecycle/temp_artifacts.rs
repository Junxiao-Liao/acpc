use std::path::{Path, PathBuf};
use std::sync::Once;
use std::time::{Duration, SystemTime};

use serde_json::json;

pub(crate) const SHIM_DIRECTORY_PREFIX: &str = "acpc-worker-bin-";
pub(crate) const SOCKET_DIRECTORY_PREFIX: &str = "acpc-subagent-";
pub(crate) const HARNESS_CONFIG_DIRECTORY_PREFIX: &str = "acpc-harness-config-";
pub(crate) const PID_FILE_NAME: &str = "pid";
const GRACE_PERIOD_ENV: &str = "ACPC_SCAVENGE_GRACE_MS";
const DEFAULT_GRACE_PERIOD: Duration = Duration::from_secs(60);

pub(crate) fn artifact_directory(name: &str) -> PathBuf {
    std::env::temp_dir().join(name)
}

#[cfg(unix)]
pub(crate) fn socket_artifact_directories(name: &str) -> (PathBuf, Option<PathBuf>) {
    let owner_directory = artifact_directory(name);
    let mut socket_directory = owner_directory.clone();
    if socket_directory.join("control.sock").as_os_str().len() > 96 {
        socket_directory = Path::new("/tmp").join(name);
    }
    let owner = (socket_directory != owner_directory).then_some(owner_directory);
    (socket_directory, owner)
}

pub(crate) fn write_pid_marker(directory: &Path) -> std::io::Result<()> {
    crate::private_fs::write_private_file(
        &directory.join(PID_FILE_NAME),
        format!("{}\n", std::process::id()).as_bytes(),
    )
}

pub fn remove_leftover_directories_in_background() {
    tokio::task::spawn_blocking(scavenge_orphans_once);
}

pub(crate) fn scavenge_orphans_once() {
    static SCAN: Once = Once::new();
    SCAN.call_once(|| {
        for base in scan_bases() {
            scan_base(&base);
        }
    });
}

#[cfg(unix)]
fn scan_bases() -> Vec<PathBuf> {
    let relocated = PathBuf::from("/tmp");
    let mut bases = vec![std::env::temp_dir()];
    if !bases.contains(&relocated) {
        bases.push(relocated);
    }
    bases
}

#[cfg(not(unix))]
fn scan_bases() -> Vec<PathBuf> {
    vec![std::env::temp_dir()]
}

fn scan_base(base: &Path) {
    let Ok(entries) = std::fs::read_dir(base) else {
        return;
    };
    for entry in entries.flatten() {
        collect_if_orphan(&entry.path());
    }
}

fn collect_if_orphan(directory: &Path) {
    let Some(name) = directory.file_name().and_then(|name| name.to_str()) else {
        return;
    };
    let ours = [
        SHIM_DIRECTORY_PREFIX,
        SOCKET_DIRECTORY_PREFIX,
        HARNESS_CONFIG_DIRECTORY_PREFIX,
    ];
    if !ours.iter().any(|prefix| name.starts_with(prefix)) {
        return;
    }
    let Ok(metadata) = std::fs::symlink_metadata(directory) else {
        return;
    };
    if !metadata.is_dir() {
        return;
    }
    if !older_than_grace_period(&metadata) {
        return;
    }
    let Some(pid) = read_owner_pid(directory) else {
        return;
    };
    if pid_alive(pid) {
        return;
    }
    if std::fs::remove_dir_all(directory).is_ok() {
        crate::diagnostics::log(
            crate::diagnostics::LogLevel::Info,
            "orchestration",
            "temp_artifacts_scavenged",
            format!(
                "scavenged orphaned orchestration temp directory {}",
                directory.display()
            ),
            &crate::diagnostics::LogFields::new().details(json!({
                "path": directory.display().to_string(),
                "owner_pid": pid,
            })),
        );
    }
}

fn older_than_grace_period(metadata: &std::fs::Metadata) -> bool {
    let Ok(modified) = metadata.modified() else {
        return false;
    };
    match SystemTime::now().duration_since(modified) {
        Ok(age) => age >= grace_period(),
        Err(_) => false,
    }
}

fn grace_period() -> Duration {
    std::env::var(GRACE_PERIOD_ENV)
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .map_or(DEFAULT_GRACE_PERIOD, Duration::from_millis)
}

fn read_owner_pid(directory: &Path) -> Option<u32> {
    let contents = std::fs::read_to_string(directory.join(PID_FILE_NAME)).ok()?;
    contents.strip_suffix('\n')?.parse::<u32>().ok()
}

fn pid_alive(pid: u32) -> bool {
    let mut system = sysinfo::System::new();
    let target = sysinfo::Pid::from_u32(pid);
    system.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[target]), true);
    system.process(target).is_some()
}
