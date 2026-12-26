#![cfg(target_os = "linux")]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use acpc_e2e::deploy_support::run_output;
use acpc_e2e::target_binary;
use anyhow::{Context, ensure};
use serde_json::json;
use tempfile::TempDir;
use tokio::process::Command;
use tokio::time::timeout;

const IMAGE_TAG: &str = "localhost/acpc-hosted-runtime-e2e";

struct ImageGuard {
    tag: String,
}

impl Drop for ImageGuard {
    fn drop(&mut self) {
        let _ = std::process::Command::new("podman")
            .args(["image", "rm", "--force", "--ignore", &self.tag])
            .output();
    }
}

pub struct RealRuntime {
    _root: TempDir,
    pub host_root: PathBuf,
    pub workspace_root: PathBuf,
    pub runtime: PathBuf,
    pub initial_containers: BTreeSet<String>,
    _image: ImageGuard,
}

pub async fn podman(args: Vec<String>) -> anyhow::Result<std::process::Output> {
    let mut command = Command::new("podman");
    command.args(args);
    timeout(Duration::from_secs(30), run_output(&mut command))
        .await
        .context("podman command timed out")?
}

async fn podman_ok(args: Vec<String>, label: &str) -> anyhow::Result<String> {
    let output = podman(args).await?;
    ensure!(
        output.status.success(),
        "{label} failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub fn find_podman() -> anyhow::Result<PathBuf> {
    for directory in std::env::split_paths(&std::env::var_os("PATH").context("PATH unavailable")?) {
        let candidate = directory.join("podman");
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    anyhow::bail!("podman is not installed")
}

pub async fn hosted_containers() -> anyhow::Result<BTreeSet<String>> {
    let output = podman_ok(
        vec![
            "ps".into(),
            "-aq".into(),
            "--filter".into(),
            "label=io.acpc.role=hosted".into(),
        ],
        "hosted container listing",
    )
    .await?;
    Ok(output.lines().map(str::to_owned).collect())
}

async fn require_rootless_podman() -> anyhow::Result<()> {
    let rootless = podman_ok(
        vec![
            "info".into(),
            "--format".into(),
            "{{.Host.Security.Rootless}}".into(),
        ],
        "podman rootless probe",
    )
    .await?;
    ensure!(rootless.trim() == "true", "rootless Podman is unavailable");
    Ok(())
}

async fn build_agent_image(root: &Path) -> anyhow::Result<(String, ImageGuard)> {
    let context = root.join("image");
    std::fs::create_dir(&context)?;
    std::fs::copy(target_binary("hosted_agent"), context.join("hosted-agent"))?;
    std::fs::write(
        context.join("Containerfile"),
        "FROM docker.io/library/debian:trixie-slim\nCOPY --chmod=0755 hosted-agent /usr/local/bin/hosted-agent\n",
    )?;
    let tag = format!("{IMAGE_TAG}:{}", uuid::Uuid::new_v4().simple());
    podman_ok(
        vec![
            "build".into(),
            "--pull=missing".into(),
            "--tag".into(),
            tag.clone(),
            context.display().to_string(),
        ],
        "hosted fixture image build",
    )
    .await?;
    let id = podman_ok(
        vec![
            "image".into(),
            "inspect".into(),
            tag.clone(),
            "--format".into(),
            "{{.Id}}".into(),
        ],
        "hosted fixture image inspect",
    )
    .await?;
    let id = format!("sha256:{}", id.trim().trim_start_matches("sha256:"));
    ensure!(
        id.strip_prefix("sha256:")
            .is_some_and(|digest| digest.len() == 64
                && digest
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))),
        "fixture image ID is not a pinned sha256 digest: {id}"
    );
    Ok((id, ImageGuard { tag }))
}

pub fn write_runtime(
    path: &Path,
    podman: &Path,
    image: &str,
    command: &str,
    args: &[&str],
    workspace_root: Option<&Path>,
) -> anyhow::Result<()> {
    let mut config = json!({
        "podman":podman,
        "image":image,
        "command":command,
        "args":args,
    });
    if let Some(root) = workspace_root {
        config["workspace_root"] = json!(root);
        config["default_target"] = json!("fixture");
        config["targets"] = json!({
            "fixture":{
                "image":image,
                "command":command,
                "args":args,
                "default_model":"fixture-model",
                "models":{
                    "fixture-model":{"tokenizer":"cl100k_base","context_tokens":16384,"reserve_tokens":2048}
                }
            }
        });
    }
    std::fs::write(path, serde_json::to_vec(&config)?)?;
    Ok(())
}

pub async fn prepare_real_runtime() -> anyhow::Result<RealRuntime> {
    require_rootless_podman().await?;
    let podman = find_podman()?;
    let root = acpc_e2e::temporary_folder()?;
    let (image, guard) = build_agent_image(root.path()).await?;
    let workspace_root = root.path().join("workspaces");
    std::fs::create_dir(&workspace_root)?;
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&workspace_root, std::fs::Permissions::from_mode(0o700))?;
    let workspace_root = dunce::canonicalize(&workspace_root)?;
    let runtime = root.path().join("runtime.json");
    write_runtime(
        &runtime,
        &podman,
        &image,
        "/usr/local/bin/hosted-agent",
        &["--require-isolation"],
        Some(&workspace_root),
    )?;
    let host_root = root.path().join("host-state");
    std::fs::create_dir(&host_root)?;
    let initial_containers = hosted_containers().await?;
    Ok(RealRuntime {
        _root: root,
        host_root,
        workspace_root,
        runtime,
        initial_containers,
        _image: guard,
    })
}

pub async fn assert_container_set(expected: &BTreeSet<String>) -> anyhow::Result<()> {
    let actual = hosted_containers().await?;
    ensure!(
        &actual == expected,
        "hosted runtime container set changed: initial={expected:?} actual={actual:?}"
    );
    Ok(())
}
