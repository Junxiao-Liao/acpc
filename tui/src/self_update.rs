use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use anyhow::{Context, anyhow, bail, ensure};
use serde::Deserialize;
use sha2::{Digest, Sha256};

const DEFAULT_REPO: &str = "Junxiao-Liao/acpc";
const MAX_ARCHIVE_BYTES: usize = 64 * 1024 * 1024;
const MAX_SUMS_BYTES: usize = 1024 * 1024;

#[derive(Deserialize)]
struct LatestRelease {
    tag_name: String,
}

struct PlatformAsset {
    target: &'static str,
    extension: &'static str,
    binary_name: &'static str,
}

impl PlatformAsset {
    fn current() -> anyhow::Result<Self> {
        match (env::consts::OS, env::consts::ARCH) {
            ("linux", "x86_64") => Ok(Self {
                target: "x86_64-unknown-linux-gnu",
                extension: "tar.gz",
                binary_name: "acpc",
            }),
            ("macos", "aarch64") => Ok(Self {
                target: "aarch64-apple-darwin",
                extension: "tar.gz",
                binary_name: "acpc",
            }),
            ("windows", "x86_64") => Ok(Self {
                target: "x86_64-pc-windows-msvc",
                extension: "zip",
                binary_name: "acpc.exe",
            }),
            (os, arch) => bail!("no prebuilt acpc release asset is published for {os}/{arch}"),
        }
    }

    fn archive_name(&self) -> String {
        format!("acpc-{}.{}", self.target, self.extension)
    }
}

pub async fn run(
    requested_version: Option<&str>,
    check_only: bool,
    force: bool,
) -> anyhow::Result<()> {
    let asset = PlatformAsset::current()?;
    let current_version = env!("CARGO_PKG_VERSION");
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .user_agent(format!("acpc/{current_version}"))
        .build()?;

    let repo = env::var("ACPC_GITHUB_REPO")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_REPO.to_owned());
    let api_base = env::var("ACPC_RELEASE_API_URL")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| format!("https://api.github.com/repos/{repo}/releases"));
    let download_base = env::var("ACPC_RELEASE_DOWNLOAD_URL")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| format!("https://github.com/{repo}/releases/download"));

    let resolved_tag = match requested_version
        .map(str::trim)
        .filter(|v| !v.is_empty() && *v != "latest")
    {
        Some(tag) => {
            validate_tag(tag)?;
            tag.to_owned()
        }
        None => fetch_latest_tag(&client, &api_base).await?,
    };

    let normalized_tag = resolved_tag.strip_prefix('v').unwrap_or(&resolved_tag);
    let already_current = normalized_tag == current_version;

    if check_only {
        if already_current {
            println!("acpc {current_version} is already up to date.");
        } else {
            println!("Update available: acpc {current_version} -> {resolved_tag}");
        }
        return Ok(());
    }

    if already_current && !force {
        println!("acpc {current_version} is already up to date.");
        return Ok(());
    }

    let archive_name = asset.archive_name();
    let archive_url = format!("{download_base}/{resolved_tag}/{archive_name}");
    let sums_url = format!("{download_base}/{resolved_tag}/SHA256SUMS.txt");
    validate_url(&archive_url)?;
    validate_url(&sums_url)?;

    println!(
        "[1/3] Downloading acpc {resolved_tag} ({})...",
        asset.target
    );
    let archive_bytes = fetch_bytes(&client, &archive_url, MAX_ARCHIVE_BYTES).await?;
    let sums_bytes = fetch_bytes(&client, &sums_url, MAX_SUMS_BYTES).await?;
    let sums_text =
        String::from_utf8(sums_bytes).map_err(|_| anyhow!("SHA256SUMS.txt is not valid UTF-8"))?;

    println!("[2/3] Verifying SHA-256 checksum...");
    verify_checksum(&sums_text, &archive_name, &archive_bytes)?;

    let current_exe = env::current_exe().context("could not resolve current executable path")?;
    let target_exe = fs::canonicalize(&current_exe).unwrap_or(current_exe);
    let install_dir = target_exe
        .parent()
        .ok_or_else(|| anyhow!("current executable has no parent directory"))?;

    println!("[3/3] Installing to {}...", target_exe.display());
    let temp_dir = TempDir::create()?;
    let archive_path = temp_dir.path.join(&archive_name);
    fs::write(&archive_path, &archive_bytes)?;
    let extracted_bin = extract_binary(&archive_path, &temp_dir.path, &asset)?;
    replace_executable(&extracted_bin, &target_exe, install_dir)?;

    println!("Updated acpc: {current_version} -> {resolved_tag}");
    Ok(())
}

async fn fetch_latest_tag(client: &reqwest::Client, api_base: &str) -> anyhow::Result<String> {
    let url = format!("{}/latest", api_base.trim_end_matches('/'));
    validate_url(&url)?;
    let response = client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?;
    if !response.status().is_success() {
        bail!("GitHub Releases API returned HTTP {}", response.status());
    }
    let meta: LatestRelease = response
        .json()
        .await
        .map_err(|error| anyhow!("invalid release metadata JSON: {error}"))?;
    let tag = meta.tag_name.trim().to_owned();
    validate_tag(&tag)?;
    Ok(tag)
}

async fn fetch_bytes(client: &reqwest::Client, url: &str, limit: usize) -> anyhow::Result<Vec<u8>> {
    let response = client.get(url).send().await?;
    if !response.status().is_success() {
        bail!("download failed ({url}): HTTP {}", response.status());
    }
    let bytes = response.bytes().await?;
    ensure!(bytes.len() <= limit, "downloaded asset exceeds size limit");
    Ok(bytes.to_vec())
}

fn validate_tag(tag: &str) -> anyhow::Result<()> {
    ensure!(!tag.is_empty(), "release tag must not be empty");
    ensure!(
        !tag.contains("..")
            && !matches!(tag, "main" | "master" | "HEAD")
            && tag.as_bytes()[0].is_ascii_alphanumeric()
            && tag
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-')),
        "invalid release tag: {tag}"
    );
    Ok(())
}

fn validate_url(url: &str) -> anyhow::Result<()> {
    if url.starts_with("https://")
        || url.starts_with("http://127.0.0.1:")
        || url.starts_with("http://127.0.0.1/")
        || url.starts_with("http://localhost:")
        || url.starts_with("http://localhost/")
        || url.starts_with("http://[::1]:")
        || url.starts_with("http://[::1]/")
    {
        return Ok(());
    }
    bail!("refusing insecure or unsupported URL: {url} (HTTPS is required)");
}

fn verify_checksum(sums_text: &str, asset_name: &str, archive_bytes: &[u8]) -> anyhow::Result<()> {
    let expected = sums_text
        .lines()
        .find_map(|line| {
            let mut parts = line.split_whitespace();
            let hash = parts.next()?;
            let raw_file = parts.next()?;
            let cleaned = raw_file.trim_start_matches('*').trim_start_matches("./");
            if cleaned == asset_name {
                Some(hash.to_ascii_lowercase())
            } else {
                None
            }
        })
        .ok_or_else(|| anyhow!("checksum entry for {asset_name} not found in SHA256SUMS.txt"))?;
    let actual = hex::encode(Sha256::digest(archive_bytes));
    ensure!(
        actual == expected,
        "checksum mismatch for {asset_name} (expected {expected}, got {actual})"
    );
    Ok(())
}

fn extract_binary(
    archive_path: &Path,
    temp_dir: &Path,
    asset: &PlatformAsset,
) -> anyhow::Result<PathBuf> {
    let extract_dir = temp_dir.join("extract");
    fs::create_dir_all(&extract_dir)?;
    #[cfg(unix)]
    {
        let status = Command::new("tar")
            .arg("-xzf")
            .arg(archive_path)
            .arg("-C")
            .arg(&extract_dir)
            .status()
            .context("failed to run tar to extract update archive")?;
        ensure!(status.success(), "tar extraction failed");
    }
    #[cfg(windows)]
    {
        let script = format!(
            "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
            archive_path.display().to_string().replace('\'', "''"),
            extract_dir.display().to_string().replace('\'', "''"),
        );
        let status = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .status()
            .context("failed to run PowerShell Expand-Archive")?;
        ensure!(status.success(), "zip extraction failed");
    }
    let binary = extract_dir.join(asset.binary_name);
    ensure!(
        binary.is_file(),
        "release archive did not contain {}",
        asset.binary_name
    );
    Ok(binary)
}

fn replace_executable(
    new_binary: &Path,
    target_exe: &Path,
    install_dir: &Path,
) -> anyhow::Result<()> {
    let pid = std::process::id();
    let staged = install_dir.join(format!(".acpc.update.{pid}.tmp"));
    fs::copy(new_binary, &staged).with_context(|| {
        format!(
            "cannot write to {} (check permissions or re-run with sudo)",
            install_dir.display()
        )
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&staged, fs::Permissions::from_mode(0o755))?;
        if let Err(error) = fs::rename(&staged, target_exe) {
            let _ = fs::remove_file(&staged);
            return Err(error.into());
        }
    }
    #[cfg(windows)]
    {
        let backup = target_exe.with_extension("exe.old");
        let _ = fs::remove_file(&backup);
        fs::rename(target_exe, &backup)?;
        if let Err(error) = fs::rename(&staged, target_exe) {
            let _ = fs::rename(&backup, target_exe);
            let _ = fs::remove_file(&staged);
            return Err(error.into());
        }
    }
    Ok(())
}

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn create() -> anyhow::Result<Self> {
        let name = format!("acpc-update-{}", uuid::Uuid::new_v4());
        let path = env::temp_dir().join(name);
        fs::create_dir_all(&path)?;
        Ok(Self { path })
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}
