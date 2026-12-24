use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use anyhow::{Context, anyhow, bail, ensure};
use rust_i18n::t;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::cli_progress::CliStatusBar;
use crate::strings::cli;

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
            (os, arch) => {
                bail!(t!(cli::UPDATE_NO_PREBUILT_ASSET, os = os, arch = arch).to_string())
            }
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

    let stage_total = if check_only { 1 } else { 5 };
    let mut resolve_bar = CliStatusBar::start(
        1,
        stage_total,
        t!(cli::UPDATE_RESOLVING).to_string(),
    );
    let resolve_future = async {
        match requested_version
            .map(str::trim)
            .filter(|value| !value.is_empty() && *value != "latest")
        {
            Some(tag) => {
                validate_tag(tag)?;
                Ok(tag.to_owned())
            }
            None => fetch_latest_tag(&client, &api_base).await,
        }
    };
    let resolved_tag = match resolve_bar.wait_with_spinner(resolve_future).await {
        Ok(tag) => {
            resolve_bar.finish_ok(t!(cli::UPDATE_RESOLVED, tag = tag.as_str()).to_string());
            tag
        }
        Err(error) => {
            resolve_bar.finish_err();
            return Err(error);
        }
    };

    let normalized_tag = resolved_tag.strip_prefix('v').unwrap_or(&resolved_tag);
    let already_current = normalized_tag == current_version;

    if check_only {
        if already_current {
            println!("{}", t!(cli::UPDATE_UP_TO_DATE, current = current_version));
        } else {
            println!(
                "{}",
                t!(
                    cli::UPDATE_AVAILABLE,
                    current = current_version,
                    tag = resolved_tag.as_str()
                )
            );
        }
        return Ok(());
    }

    if already_current && !force {
        println!("{}", t!(cli::UPDATE_UP_TO_DATE, current = current_version));
        return Ok(());
    }

    let archive_name = asset.archive_name();
    let archive_url = format!("{download_base}/{resolved_tag}/{archive_name}");
    let sums_url = format!("{download_base}/{resolved_tag}/SHA256SUMS.txt");
    validate_url(&archive_url)?;
    validate_url(&sums_url)?;

    let temp_dir = TempDir::create()?;
    let archive_path = temp_dir.path.join(&archive_name);
    let mut download_bar = CliStatusBar::start(
        2,
        stage_total,
        t!(cli::UPDATE_DOWNLOADING, tag = resolved_tag.as_str()).to_string(),
    );
    let archive_hash = match download_archive(
        &client,
        &archive_url,
        &archive_path,
        MAX_ARCHIVE_BYTES,
        &mut download_bar,
    )
    .await
    {
        Ok(hash) => {
            download_bar
                .finish_ok(t!(cli::UPDATE_DOWNLOADED, tag = resolved_tag.as_str()).to_string());
            hash
        }
        Err(error) => {
            download_bar.finish_err();
            return Err(error);
        }
    };

    let mut verify_bar = CliStatusBar::start(
        3,
        stage_total,
        t!(cli::UPDATE_VERIFYING).to_string(),
    );
    let verify_future = async {
        let sums_bytes = fetch_bytes_limited(&client, &sums_url, MAX_SUMS_BYTES).await?;
        let sums_text = String::from_utf8(sums_bytes)
            .map_err(|_| anyhow!(t!(cli::UPDATE_SUMS_INVALID_UTF8).to_string()))?;
        verify_checksum(&sums_text, &archive_name, &archive_hash)
    };
    if let Err(error) = verify_bar.wait_with_spinner(verify_future).await {
        verify_bar.finish_err();
        return Err(error);
    }
    verify_bar.finish_ok(t!(cli::UPDATE_VERIFIED).to_string());

    let current_exe = env::current_exe().context(t!(cli::EXE_PATH_UNRESOLVED).to_string())?;
    let target_exe = fs::canonicalize(&current_exe).unwrap_or(current_exe);
    let install_dir = target_exe
        .parent()
        .ok_or_else(|| anyhow!(t!(cli::EXE_NO_PARENT_DIRECTORY).to_string()))?
        .to_path_buf();

    let mut install_bar = CliStatusBar::start(
        4,
        stage_total,
        t!(cli::UPDATE_INSTALLING).to_string(),
    );
    let install_archive_path = archive_path.clone();
    let install_temp_dir = temp_dir.path.clone();
    let install_target_exe = target_exe.clone();
    let install_task_dir = install_dir.clone();
    let install_task = tokio::task::spawn_blocking(move || {
        let extracted_binary = extract_binary(&install_archive_path, &install_temp_dir, &asset)?;
        replace_executable(&extracted_binary, &install_target_exe, &install_task_dir)
    });
    let install_result = install_bar
        .wait_with_spinner(async move {
            match install_task.await {
                Ok(result) => result,
                Err(error) => Err(anyhow::Error::new(error)),
            }
        })
        .await;
    if let Err(error) = install_result {
        install_bar.finish_err();
        return Err(error);
    }
    install_bar.finish_ok(t!(cli::UPDATE_INSTALLED).to_string());

    let complete_bar = CliStatusBar::start(
        5,
        stage_total,
        t!(cli::UPDATE_COMPLETING).to_string(),
    );
    complete_bar.finish_ok(t!(cli::UPDATE_COMPLETED).to_string());
    println!(
        "{}",
        t!(
            cli::UPDATE_UPDATED,
            current = current_version,
            tag = resolved_tag.as_str()
        )
    );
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
        bail!(t!(cli::UPDATE_API_HTTP_ERROR, status = response.status()).to_string());
    }
    let meta: LatestRelease = response
        .json()
        .await
        .map_err(|error| anyhow!(t!(cli::UPDATE_INVALID_METADATA, error = error).to_string()))?;
    let tag = meta.tag_name.trim().to_owned();
    validate_tag(&tag)?;
    Ok(tag)
}

async fn download_archive(
    client: &reqwest::Client,
    url: &str,
    destination: &Path,
    limit: usize,
    bar: &mut CliStatusBar,
) -> anyhow::Result<String> {
    let mut response = client.get(url).send().await?;
    if !response.status().is_success() {
        bail!(
            t!(
                cli::UPDATE_DOWNLOAD_FAILED,
                url = url,
                status = response.status()
            )
            .to_string()
        );
    }
    let total_bytes = response.content_length();
    if let Some(total) = total_bytes {
        ensure!(
            total <= limit as u64,
            t!(cli::UPDATE_ASSET_TOO_LARGE).to_string()
        );
    }
    let mut file = tokio::fs::File::create(destination).await?;
    let mut hasher = Sha256::new();
    let mut downloaded = 0_u64;
    bar.set_bytes(downloaded, total_bytes);
    while let Some(chunk) = response.chunk().await? {
        downloaded = downloaded.saturating_add(chunk.len() as u64);
        ensure!(
            downloaded <= limit as u64,
            t!(cli::UPDATE_ASSET_TOO_LARGE).to_string()
        );
        file.write_all(&chunk).await?;
        hasher.update(&chunk);
        bar.set_bytes(downloaded, total_bytes);
    }
    file.flush().await?;
    Ok(hex::encode(hasher.finalize()))
}

async fn fetch_bytes_limited(
    client: &reqwest::Client,
    url: &str,
    limit: usize,
) -> anyhow::Result<Vec<u8>> {
    let mut response = client.get(url).send().await?;
    if !response.status().is_success() {
        bail!(
            t!(
                cli::UPDATE_DOWNLOAD_FAILED,
                url = url,
                status = response.status()
            )
            .to_string()
        );
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            bytes.len().saturating_add(chunk.len()) <= limit,
            t!(cli::UPDATE_ASSET_TOO_LARGE).to_string()
        );
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

fn validate_tag(tag: &str) -> anyhow::Result<()> {
    ensure!(!tag.is_empty(), t!(cli::UPDATE_TAG_EMPTY).to_string());
    ensure!(
        !tag.contains("..")
            && !matches!(tag, "main" | "master" | "HEAD")
            && tag.as_bytes()[0].is_ascii_alphanumeric()
            && tag
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-')),
        t!(cli::UPDATE_INVALID_TAG, tag = tag).to_string()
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
    bail!(t!(cli::UPDATE_INSECURE_URL, url = url).to_string());
}

fn verify_checksum(sums_text: &str, asset_name: &str, actual: &str) -> anyhow::Result<()> {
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
        .ok_or_else(|| anyhow!(t!(cli::UPDATE_CHECKSUM_MISSING, asset = asset_name).to_string()))?;
    ensure!(
        actual == expected.as_str(),
        t!(
            cli::UPDATE_CHECKSUM_MISMATCH,
            asset = asset_name,
            expected = expected,
            actual = actual
        )
        .to_string()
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
            .context(t!(cli::UPDATE_TAR_RUN_FAILED).to_string())?;
        ensure!(
            status.success(),
            t!(cli::UPDATE_TAR_EXTRACTION_FAILED).to_string()
        );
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
            .context(t!(cli::UPDATE_POWERSHELL_RUN_FAILED).to_string())?;
        ensure!(
            status.success(),
            t!(cli::UPDATE_ZIP_EXTRACTION_FAILED).to_string()
        );
    }
    let binary = extract_dir.join(asset.binary_name);
    ensure!(
        binary.is_file(),
        t!(
            cli::UPDATE_BINARY_MISSING_IN_ARCHIVE,
            binary = asset.binary_name
        )
        .to_string()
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
    fs::copy(new_binary, &staged)
        .with_context(|| t!(cli::UPDATE_CANNOT_WRITE, path = install_dir.display()).into_owned())?;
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
