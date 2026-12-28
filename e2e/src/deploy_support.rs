use crate::failure_details::{ShownAsyncCommand, ShownCommand};
use std::path::{Path, PathBuf};

use anyhow::ensure;
use tempfile::TempDir;

use crate::hosted_support::accounts::PASSWORD_HASH;

pub const WEB_PAGE: &str = "<!doctype html><title>acpc</title>";
pub const WEB_SCRIPT: &str = "document.title = 'started'";

pub struct ComposeGuard {
    project: String,
    files: Vec<PathBuf>,
    env: Vec<(String, String)>,
}

impl ComposeGuard {
    pub fn new(project: String, files: Vec<PathBuf>, env: Vec<(String, String)>) -> Self {
        Self {
            project,
            files,
            env,
        }
    }
}

impl Drop for ComposeGuard {
    fn drop(&mut self) {
        let mut command = std::process::Command::new("podman");
        command.arg("compose");
        for file in &self.files {
            command.arg("--file").arg(file);
        }
        command.args(["down", "--volumes"]);
        command.env("COMPOSE_PROJECT_NAME", &self.project);
        for (key, value) in &self.env {
            command.env(key, value);
        }
        let _ = command.shown_output();
    }
}

pub fn stage_deploy_fixture() -> anyhow::Result<TempDir> {
    let root = crate::temporary_folder()?;
    let deploy = root.path().join("deploy");
    let target = root.path().join("target/debug");
    std::fs::create_dir_all(&deploy)?;
    std::fs::create_dir_all(&target)?;
    for name in [
        "Dockerfile",
        "Dockerfile.dockerignore",
        "Caddyfile",
        "compose.tunnel.yml",
        "compose.pages.yml",
        "compose.build.yml",
        "auth.example.json",
    ] {
        std::fs::copy(
            crate::workspace_root().join("deploy").join(name),
            deploy.join(name),
        )?;
    }
    std::fs::copy(crate::resolve_acpc_host_bin(), target.join("acpc-host"))?;
    write_web_app(&root.path().join("web/dist"))?;
    Ok(root)
}

pub fn write_web_app(folder: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(folder.join("assets"))?;
    std::fs::write(folder.join("index.html"), WEB_PAGE)?;
    std::fs::write(folder.join("assets/index-1a2b.js"), WEB_SCRIPT)?;
    std::fs::copy(
        crate::workspace_root().join("web/public/_headers"),
        folder.join("_headers"),
    )?;
    Ok(())
}

pub fn write_auth_fixture(deploy: &Path) -> anyhow::Result<()> {
    let example = std::fs::read(deploy.join("auth.example.json"))?;
    let mut settings: serde_json::Value = serde_json::from_slice(&example)?;
    settings["admin"]["password_hash"] = PASSWORD_HASH.into();
    std::fs::write(deploy.join("auth.json"), settings.to_string())?;
    std::fs::write(
        deploy.join("host.env"),
        format!("ACPC_SIGNING_KEY={}\n", "0".repeat(63) + "1"),
    )?;
    Ok(())
}

pub async fn run_output(
    command: &mut tokio::process::Command,
) -> anyhow::Result<std::process::Output> {
    Ok(command.shown_output().await?)
}

pub async fn run_ok(command: &mut tokio::process::Command, label: &str) -> anyhow::Result<String> {
    let output = run_output(command).await?;
    ensure!(
        output.status.success(),
        "{label} failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub fn compose_command(
    deploy: &Path,
    project: &str,
    files: &[PathBuf],
    env: &[(String, String)],
) -> tokio::process::Command {
    let mut command = tokio::process::Command::new("podman");
    command.arg("compose");
    for file in files {
        command.arg("--file").arg(file);
    }
    command.current_dir(deploy);
    command.env("COMPOSE_PROJECT_NAME", project);
    command.env(
        "PODMAN_COMPOSE_PROVIDER",
        std::env::var("PODMAN_COMPOSE_PROVIDER").unwrap_or_else(|_| "podman-compose".into()),
    );
    for (key, value) in env {
        command.env(key, value);
    }
    command
}

pub fn podman_command(args: &[&str]) -> tokio::process::Command {
    let mut command = tokio::process::Command::new("podman");
    command.args(args);
    command
}
