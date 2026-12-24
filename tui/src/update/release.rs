use std::env;
use std::path::Path;

use anyhow::{anyhow, bail, ensure};
use rust_i18n::t;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::cli_progress::CliStatusBar;
use crate::strings::cli;

const DEFAULT_REPO: &str = "Junxiao-Liao/acpc";

#[derive(Deserialize)]
struct LatestRelease {
    tag_name: String,
}

pub(crate) struct ReleaseEndpoints {
    pub(crate) api_base: String,
    pub(crate) download_base: String,
}

impl ReleaseEndpoints {
    pub(crate) fn from_environment() -> Self {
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
        Self {
            api_base,
            download_base,
        }
    }
}

pub(crate) async fn fetch_latest_tag(
    client: &reqwest::Client,
    api_base: &str,
) -> anyhow::Result<String> {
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

pub(crate) async fn download_archive(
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

pub(crate) async fn fetch_bytes_limited(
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

pub(crate) fn validate_tag(tag: &str) -> anyhow::Result<()> {
    ensure!(!tag.is_empty(), t!(cli::UPDATE_TAG_EMPTY).to_string());
    ensure!(
        !tag.contains("..")
            && !matches!(tag, "main" | "master" | "HEAD")
            && tag.starts_with(|first: char| first.is_ascii_alphanumeric())
            && tag
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-')),
        t!(cli::UPDATE_INVALID_TAG, tag = tag).to_string()
    );
    Ok(())
}

pub(crate) fn validate_url(raw_url: &str) -> anyhow::Result<()> {
    let parsed = url::Url::parse(raw_url)
        .map_err(|_| anyhow!(t!(cli::UPDATE_INSECURE_URL, url = raw_url).to_string()))?;
    let loopback_http = parsed.scheme() == "http"
        && parsed.host_str().is_some_and(|host| {
            host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "::1"
        });
    ensure!(
        parsed.username().is_empty()
            && parsed.password().is_none()
            && (parsed.scheme() == "https" || loopback_http),
        t!(cli::UPDATE_INSECURE_URL, url = raw_url).to_string()
    );
    Ok(())
}

pub(crate) fn verify_checksum(
    sums_text: &str,
    asset_name: &str,
    actual: &str,
) -> anyhow::Result<()> {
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
