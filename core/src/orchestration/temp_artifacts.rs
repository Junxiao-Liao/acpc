use std::path::{Path, PathBuf};
use std::sync::Once;
use std::time::{Duration, SystemTime};

use serde_json::json;

pub(crate) const SHIM_DIRECTORY_PREFIX: &str = "acpc-worker-bin-";
pub(crate) const SOCKET_DIRECTORY_PREFIX: &str = "acpc-subagent-";
pub(crate) const PID_FILE_NAME: &str = "pid";
const GRACE_PERIOD_ENV: &str = "ACPC_SCAVENGE_GRACE_MS";
const DEFAULT_GRACE_PERIOD: Duration = Duration::from_secs(60);

pub(crate) fn write_pid_marker(directory: &Path) -> std::io::Result<()> {
    std::fs::write(
        directory.join(PID_FILE_NAME),
        format!("{}\n", std::process::id()),
    )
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
    if !name.starts_with(SHIM_DIRECTORY_PREFIX) && !name.starts_with(SOCKET_DIRECTORY_PREFIX) {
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
            crate::diagnostics::LogFields::new().details(json!({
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
        .map(Duration::from_millis)
        .unwrap_or(DEFAULT_GRACE_PERIOD)
}

fn read_owner_pid(directory: &Path) -> Option<u32> {
    let contents = std::fs::read_to_string(directory.join(PID_FILE_NAME)).ok()?;
    contents.strip_suffix('\n')?.parse::<u32>().ok()
}

#[cfg(unix)]
fn pid_alive(pid: u32) -> bool {
    let Ok(raw) = i32::try_from(pid) else {
        return true;
    };
    match nix::sys::signal::kill(nix::unistd::Pid::from_raw(raw), None) {
        Ok(()) => true,
        Err(nix::errno::Errno::EPERM) => true,
        Err(_) => false,
    }
}

#[cfg(not(unix))]
fn pid_alive(_pid: u32) -> bool {
    true
}
