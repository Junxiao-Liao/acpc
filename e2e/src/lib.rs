#![expect(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "every module is E2E fixture or assertion code, where a panic is how a broken fixture or a failed check aborts the scenario"
)]

pub mod acpc_world;
pub mod bridge_host;
pub mod db_fixtures;
pub mod deploy_support;
pub mod failure_details;
pub mod fake_acp;
pub use fake_acp::{
    controls as fake_acp_controls, runtime as fake_acp_runtime, session as fake_acp_session,
    spec as fake_acp_spec, steps as fake_acp_steps, steps_mcp as fake_acp_steps_mcp,
    steps_requests as fake_acp_steps_requests, steps_updates as fake_acp_steps_updates,
    steps_worker as fake_acp_steps_worker, subagent_update as fake_acp_subagent_update,
    turns as fake_acp_turns,
};
pub mod host_client;
pub mod hosted_support;
pub mod interactive;
pub mod mcp_client;
pub mod mock_http;
pub mod orchestration_support;
pub mod process;
pub mod process_control;
pub mod pty;
pub mod sqlite;
pub mod tui_support;
pub mod unwritable_output;
mod whole_frames;
mod windows_terminal_keys;

use crate::failure_details::{ShownAsyncCommand, ShownCommand};
use std::path::{Path, PathBuf};

pub fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map_or_else(|| PathBuf::from(".."), Path::to_path_buf)
}

pub fn resolve_acpc_bin() -> PathBuf {
    if let Some(path) = std::env::var_os("ACPC_BIN") {
        return PathBuf::from(path);
    }
    target_binary("acpc")
}

pub fn resolve_acpc_host_bin() -> PathBuf {
    if let Some(path) = std::env::var_os("ACPC_HOST_BIN") {
        return PathBuf::from(path);
    }
    target_binary("acpc-host")
}

pub fn resolve_fake_acp_bin() -> PathBuf {
    if let Some(path) = std::env::var_os("ACPC_FAKE_ACP_BIN") {
        return PathBuf::from(path);
    }
    target_binary("fake_acp")
}

pub fn target_binary(name: &str) -> PathBuf {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let mut candidates = Vec::new();
    if let Ok(executable) = std::env::current_exe()
        && let Some(deps) = executable.parent()
        && let Some(profile) = deps.parent()
    {
        candidates.push(profile.join(&file));
        if let Some(profile_name) = profile.file_name()
            && let Some(target) = std::env::var_os("CARGO_TARGET_DIR")
        {
            candidates.push(Path::new(&target).join(profile_name).join(&file));
        }
    }
    candidates.push(workspace_root().join("target").join("debug").join(&file));
    candidates.push(workspace_root().join("target").join("ci").join(&file));
    candidates.push(workspace_root().join("target").join("release").join(&file));
    if let Some(target) = std::env::var_os("CARGO_TARGET_DIR") {
        candidates.push(Path::new(&target).join("debug").join(&file));
        candidates.push(Path::new(&target).join("ci").join(&file));
        candidates.push(Path::new(&target).join("release").join(&file));
    }
    for candidate in &candidates {
        if candidate.exists() {
            return candidate.clone();
        }
    }
    candidates
        .into_iter()
        .next()
        .unwrap_or_else(|| workspace_root().join("target").join("debug").join(file))
}

pub fn fake_acp_env(spec: &fake_acp_spec::Scenario) -> (String, String) {
    ("ACPC_FAKE_SCENARIO".into(), spec.to_json())
}

pub fn temporary_folder() -> std::io::Result<tempfile::TempDir> {
    tempfile::tempdir_in(dunce::canonicalize(std::env::temp_dir())?)
}

pub fn temporary_folder_variables(folder: &Path) -> [(&'static str, String); 3] {
    ["TMPDIR", "TEMP", "TMP"].map(|name| (name, folder.display().to_string()))
}

pub struct TestDir {
    inner: tempfile::TempDir,
}

impl TestDir {
    pub fn new() -> anyhow::Result<Self> {
        Ok(Self {
            inner: temporary_folder()?,
        })
    }

    pub fn path(&self) -> &Path {
        self.inner.path()
    }

    pub fn workspace(&self) -> PathBuf {
        let path = self.inner.path().join("workspace");
        std::fs::create_dir_all(&path).ok();
        path
    }

    pub fn data(&self) -> PathBuf {
        self.inner.path().join("data")
    }

    pub fn join(&self, name: &str) -> PathBuf {
        self.inner.path().join(name)
    }
}

pub fn seed_harness(
    data_dir: &Path,
    harness_id: &str,
    command: &Path,
    args: &[String],
    env: &[(String, String)],
    default: bool,
) -> anyhow::Result<()> {
    let mut command_line = vec![
        resolve_acpc_bin().display().to_string(),
        "--data-dir".into(),
        data_dir.display().to_string(),
        "harness".into(),
        "add".into(),
        harness_id.into(),
        command.display().to_string(),
    ];
    for arg in args {
        command_line.push("--arg".into());
        command_line.push(arg.clone());
    }
    for (key, value) in env {
        command_line.push("--env".into());
        command_line.push(format!("{key}={value}"));
    }
    if default {
        command_line.push("--default".into());
    }
    let (program, rest) = command_line
        .split_first()
        .ok_or_else(|| anyhow::anyhow!("missing harness add program"))?;
    let output = std::process::Command::new(program)
        .args(rest)
        .shown_output()?;
    if !output.status.success() {
        anyhow::bail!(
            "harness add {harness_id} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(())
}

pub fn seed_fake_harness(
    data_dir: &Path,
    harness_id: &str,
    spec: &fake_acp_spec::Scenario,
    default: bool,
) -> anyhow::Result<()> {
    let (key, value) = fake_acp_env(spec);
    seed_harness(
        data_dir,
        harness_id,
        &resolve_fake_acp_bin(),
        &[],
        &[(key, value)],
        default,
    )
}

pub fn session_id_from_stderr(stderr: &str) -> Option<String> {
    stderr
        .lines()
        .find_map(|line| line.strip_prefix("Session: "))
        .map(str::to_owned)
}

pub async fn replay_events(
    data_dir: &Path,
    session_id: &str,
    after_seq: Option<i64>,
) -> anyhow::Result<Vec<serde_json::Value>> {
    let mut command = vec![
        resolve_acpc_bin().display().to_string(),
        "--data-dir".into(),
        data_dir.display().to_string(),
        "--replay".into(),
        session_id.into(),
    ];
    if let Some(after) = after_seq {
        command.push("--after-seq".into());
        command.push(after.to_string());
    }
    let (program, rest) = command
        .split_first()
        .ok_or_else(|| anyhow::anyhow!("missing replay program"))?;
    let output = tokio::process::Command::new(program)
        .args(rest)
        .shown_output()
        .await?;
    if !output.status.success() {
        anyhow::bail!("replay failed: {}", String::from_utf8_lossy(&output.stderr));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut events = Vec::new();
    for line in stdout.lines() {
        if line.trim().is_empty() {
            continue;
        }
        events.push(serde_json::from_str::<serde_json::Value>(line)?);
    }
    Ok(events)
}

pub fn fixture_log_clean(path: &Path) -> Result<(), String> {
    match std::fs::read_to_string(path) {
        Ok(contents) if !contents.trim().is_empty() => {
            Err(format!("fixture diagnostics: {contents}"))
        }
        _ => Ok(()),
    }
}

pub fn process_alive(pid: u32) -> bool {
    process_control::process_alive(pid)
}
