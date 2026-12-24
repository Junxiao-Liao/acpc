use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, anyhow, bail, ensure};
use rust_i18n::t;

use crate::cli_progress::CliStatusBar;
use crate::self_update_release::{
    ReleaseEndpoints, download_archive, fetch_bytes_limited, fetch_latest_tag, validate_tag,
    validate_url, verify_checksum,
};
use crate::strings::cli;

const MAX_ARCHIVE_BYTES: usize = 64 * 1024 * 1024;
const MAX_SUMS_BYTES: usize = 1024 * 1024;

#[derive(Clone, Copy)]
enum ArchiveFormat {
    TarGz,
    Zip,
}

impl ArchiveFormat {
    fn extension(self) -> &'static str {
        match self {
            Self::TarGz => "tar.gz",
            Self::Zip => "zip",
        }
    }
}

#[derive(Clone, Copy)]
struct PlatformAsset {
    target: &'static str,
    format: ArchiveFormat,
    binary_name: &'static str,
}

impl PlatformAsset {
    fn current() -> anyhow::Result<Self> {
        match (env::consts::OS, env::consts::ARCH) {
            ("linux", "x86_64") => Ok(Self {
                target: "x86_64-unknown-linux-gnu",
                format: ArchiveFormat::TarGz,
                binary_name: "acpc",
            }),
            ("macos", "aarch64") => Ok(Self {
                target: "aarch64-apple-darwin",
                format: ArchiveFormat::TarGz,
                binary_name: "acpc",
            }),
            ("windows", "x86_64") => Ok(Self {
                target: "x86_64-pc-windows-msvc",
                format: ArchiveFormat::Zip,
                binary_name: "acpc.exe",
            }),
            (os, arch) => {
                bail!(t!(cli::UPDATE_NO_PREBUILT_ASSET, os = os, arch = arch).to_string())
            }
        }
    }

    fn archive_name(&self) -> String {
        format!("acpc-{}.{}", self.target, self.format.extension())
    }
}

pub(crate) async fn run(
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
    let endpoints = ReleaseEndpoints::from_environment();
    let stage_total = if check_only { 1 } else { 5 };
    let resolved_tag = resolve_tag(&client, &endpoints, requested_version, stage_total).await?;
    let normalized_tag = resolved_tag.strip_prefix('v').unwrap_or(&resolved_tag);
    let already_current = normalized_tag == current_version;
    if check_only {
        print_check_result(current_version, &resolved_tag, already_current);
        return Ok(());
    }
    if already_current && !force {
        println!("{}", t!(cli::UPDATE_UP_TO_DATE, current = current_version));
        return Ok(());
    }
    let archive_name = asset.archive_name();
    let archive_url = format!(
        "{}/{resolved_tag}/{archive_name}",
        endpoints.download_base.trim_end_matches('/')
    );
    let sums_url = format!(
        "{}/{resolved_tag}/SHA256SUMS.txt",
        endpoints.download_base.trim_end_matches('/')
    );
    validate_url(&archive_url)?;
    validate_url(&sums_url)?;
    let temp_dir = tempfile::TempDir::new()?;
    let archive_path = temp_dir.path().join(&archive_name);
    let archive_hash = download_stage(
        &client,
        &archive_url,
        &archive_path,
        &resolved_tag,
        stage_total,
    )
    .await?;
    verify_stage(
        &client,
        &sums_url,
        &archive_name,
        &archive_hash,
        stage_total,
    )
    .await?;
    install_stage(&archive_path, temp_dir.path(), asset, stage_total).await?;
    finish_update(current_version, &resolved_tag, stage_total);
    Ok(())
}

async fn resolve_tag(
    client: &reqwest::Client,
    endpoints: &ReleaseEndpoints,
    requested_version: Option<&str>,
    stage_total: usize,
) -> anyhow::Result<String> {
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
            None => fetch_latest_tag(client, &endpoints.api_base).await,
        }
    };
    match resolve_bar.wait_with_spinner(resolve_future).await {
        Ok(tag) => {
            resolve_bar.finish_ok(t!(cli::UPDATE_RESOLVED, tag = tag.as_str()).to_string());
            Ok(tag)
        }
        Err(error) => {
            resolve_bar.finish_err();
            Err(error)
        }
    }
}

fn print_check_result(current_version: &str, resolved_tag: &str, already_current: bool) {
    if already_current {
        println!("{}", t!(cli::UPDATE_UP_TO_DATE, current = current_version));
    } else {
        println!(
            "{}",
            t!(
                cli::UPDATE_AVAILABLE,
                current = current_version,
                tag = resolved_tag
            )
        );
    }
}

async fn download_stage(
    client: &reqwest::Client,
    archive_url: &str,
    archive_path: &Path,
    resolved_tag: &str,
    stage_total: usize,
) -> anyhow::Result<String> {
    let mut download_bar = CliStatusBar::start(
        2,
        stage_total,
        t!(cli::UPDATE_DOWNLOADING, tag = resolved_tag).to_string(),
    );
    match download_archive(
        client,
        archive_url,
        archive_path,
        MAX_ARCHIVE_BYTES,
        &mut download_bar,
    )
    .await
    {
        Ok(hash) => {
            download_bar.finish_ok(t!(cli::UPDATE_DOWNLOADED, tag = resolved_tag).to_string());
            Ok(hash)
        }
        Err(error) => {
            download_bar.finish_err();
            Err(error)
        }
    }
}

async fn verify_stage(
    client: &reqwest::Client,
    sums_url: &str,
    archive_name: &str,
    archive_hash: &str,
    stage_total: usize,
) -> anyhow::Result<()> {
    let mut verify_bar = CliStatusBar::start(
        3,
        stage_total,
        t!(cli::UPDATE_VERIFYING).to_string(),
    );
    let verify_future = async {
        let sums_bytes = fetch_bytes_limited(client, sums_url, MAX_SUMS_BYTES).await?;
        let sums_text = String::from_utf8(sums_bytes)
            .map_err(|_| anyhow!(t!(cli::UPDATE_SUMS_INVALID_UTF8).to_string()))?;
        verify_checksum(&sums_text, archive_name, archive_hash)
    };
    if let Err(error) = verify_bar.wait_with_spinner(verify_future).await {
        verify_bar.finish_err();
        return Err(error);
    }
    verify_bar.finish_ok(t!(cli::UPDATE_VERIFIED).to_string());
    Ok(())
}

async fn install_stage(
    archive_path: &Path,
    temp_path: &Path,
    asset: PlatformAsset,
    stage_total: usize,
) -> anyhow::Result<()> {
    let mut install_bar = CliStatusBar::start(
        4,
        stage_total,
        t!(cli::UPDATE_INSTALLING).to_string(),
    );
    let install_archive_path = archive_path.to_path_buf();
    let install_temp_path = temp_path.to_path_buf();
    let install_task = tokio::task::spawn_blocking(move || {
        let extracted_binary = extract_binary(&install_archive_path, &install_temp_path, asset)?;
        self_replace::self_replace(&extracted_binary).map_err(anyhow::Error::new)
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
    Ok(())
}

fn finish_update(current_version: &str, resolved_tag: &str, stage_total: usize) {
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
            tag = resolved_tag
        )
    );
}

fn extract_binary(
    archive_path: &Path,
    temp_dir: &Path,
    asset: PlatformAsset,
) -> anyhow::Result<PathBuf> {
    let extract_dir = temp_dir.join("extract");
    fs::create_dir_all(&extract_dir)?;
    match asset.format {
        ArchiveFormat::TarGz => extract_tar_gz(archive_path, &extract_dir)?,
        ArchiveFormat::Zip => extract_zip(archive_path, &extract_dir)?,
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

fn extract_tar_gz(archive_path: &Path, extract_dir: &Path) -> anyhow::Result<()> {
    let archive_file = fs::File::open(archive_path)?;
    let decoder = flate2::read::GzDecoder::new(archive_file);
    tar::Archive::new(decoder)
        .unpack(extract_dir)
        .with_context(|| t!(cli::UPDATE_ARCHIVE_EXTRACTION_FAILED).into_owned())
}

fn extract_zip(archive_path: &Path, extract_dir: &Path) -> anyhow::Result<()> {
    let archive_file = fs::File::open(archive_path)?;
    zip::ZipArchive::new(archive_file)?
        .extract(extract_dir)
        .with_context(|| t!(cli::UPDATE_ARCHIVE_EXTRACTION_FAILED).into_owned())
}
