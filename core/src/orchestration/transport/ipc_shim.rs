use std::path::PathBuf;

use uuid::Uuid;

use crate::orchestration::ipc_bridge::IpcEndpoint;
use crate::orchestration::temp_artifacts::{
    SHIM_DIRECTORY_PREFIX, artifact_directory, write_pid_marker,
};
use crate::registry::Harness;
use crate::worker_process::SHELL_COMMAND_ARGUMENT;

#[derive(Clone)]
pub(crate) struct PreparedShim {
    pub command: String,
    pub directory: PathBuf,
}

pub(crate) fn prepare_shim() -> anyhow::Result<Option<PreparedShim>> {
    let executable = std::env::current_exe()?;
    let name = format!("{SHIM_DIRECTORY_PREFIX}{}", Uuid::new_v4());
    let directory = artifact_directory(&name);
    crate::private_fs::create_private_dir_all(&directory)?;
    if let Err(error) = write_pid_marker(&directory) {
        let _ = std::fs::remove_dir_all(&directory);
        return Err(error.into());
    }
    if let Err(error) = write_shim_script(&directory, &executable) {
        let _ = std::fs::remove_dir_all(&directory);
        return Err(error);
    }
    Ok(Some(PreparedShim {
        command: "acpc-worker".to_owned(),
        directory,
    }))
}

pub(crate) fn fallback_command() -> String {
    let executable = std::env::current_exe().map_or_else(
        |_| "acpc".to_owned(),
        |path| shell_quote(&path.to_string_lossy()),
    );
    format!("{executable} {SHELL_COMMAND_ARGUMENT}")
}

pub(crate) fn inject_harness_env(
    harness: &Harness,
    endpoint: &IpcEndpoint,
    token: &str,
    shim: Option<&PreparedShim>,
) -> Harness {
    let mut harness = harness.clone();
    harness.env.insert(
        crate::orchestration::ipc_bridge::SOCKET_ENV.to_owned(),
        endpoint.location.clone(),
    );
    harness.env.insert(
        crate::orchestration::ipc_bridge::TOKEN_ENV.to_owned(),
        token.to_owned(),
    );
    if let Some(shim) = shim {
        let existing = harness
            .env
            .get("PATH")
            .map(std::ffi::OsString::from)
            .or_else(|| std::env::var_os("PATH"))
            .unwrap_or_default();
        let search_directories = std::iter::once(shim.directory.clone())
            .chain(std::env::split_paths(&existing).filter(|path| !path.as_os_str().is_empty()));
        if let Ok(path) = std::env::join_paths(search_directories)
            && let Some(path) = path.to_str()
        {
            harness.env.insert("PATH".to_owned(), path.to_owned());
        }
    }
    harness
}

fn write_shim_script(
    directory: &std::path::Path,
    executable: &std::path::Path,
) -> anyhow::Result<()> {
    write_platform_shim_script(directory, executable)
}

#[cfg(windows)]
fn write_platform_shim_script(
    directory: &std::path::Path,
    executable: &std::path::Path,
) -> anyhow::Result<()> {
    let path = directory.join("acpc-worker.cmd");
    let script = format!(
        "@echo off\r\n\"{}\" {SHELL_COMMAND_ARGUMENT} %*\r\n",
        executable.display()
    );
    crate::private_fs::write_private_file(&path, script.as_bytes())?;
    Ok(())
}

#[cfg(not(windows))]
fn write_platform_shim_script(
    directory: &std::path::Path,
    executable: &std::path::Path,
) -> anyhow::Result<()> {
    let path = directory.join("acpc-worker");
    let script = format!(
        "#!/bin/sh\nexec {} {SHELL_COMMAND_ARGUMENT} \"$@\"\n",
        shell_quote(&executable.to_string_lossy())
    );
    crate::private_fs::write_private_file(&path, script.as_bytes())?;
    crate::private_fs::set_executable_private(&path)?;
    Ok(())
}

#[cfg(windows)]
fn shell_quote(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "\\\""))
}

#[cfg(not(windows))]
fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\"'\"'"))
}
