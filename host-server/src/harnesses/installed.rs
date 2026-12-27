use std::path::{Path, PathBuf};
use std::sync::Arc;

use acpc_core::private_fs::create_private_dir_all;
use anyhow::{Context, ensure};
use reqwest::Client;
use rust_i18n::t;
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;
use tokio::io::AsyncWriteExt;

use super::releases::Release;
use super::strings::{ANSWERED, ARCHIVE_WITHOUT_COMMAND, WRONG_CHECKSUM};

pub(crate) struct InstalledVersion {
    pub version: String,
    pub folder: PathBuf,
    replaced: std::sync::atomic::AtomicBool,
}

impl InstalledVersion {
    fn at(folder: PathBuf, version: String) -> Arc<Self> {
        Arc::new(Self {
            version,
            folder,
            replaced: std::sync::atomic::AtomicBool::new(false),
        })
    }

    pub(super) fn delete_after_last_use(&self) {
        self.replaced
            .store(true, std::sync::atomic::Ordering::Release);
    }
}

impl Drop for InstalledVersion {
    fn drop(&mut self) {
        if self.replaced.load(std::sync::atomic::Ordering::Acquire) {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }
}

#[derive(Clone)]
pub(super) struct HarnessFolder(PathBuf);

impl HarnessFolder {
    pub(super) fn of(root: &Path, harness: &str) -> Self {
        Self(root.join("harnesses").join(harness))
    }

    pub(super) fn keep_newest(&self) -> Option<Arc<InstalledVersion>> {
        let mut versions: Vec<_> = std::fs::read_dir(&self.0)
            .ok()?
            .flatten()
            .filter_map(|entry| {
                let changed = entry.metadata().ok()?.modified().ok()?;
                Some((changed, entry.path()))
            })
            .collect();
        versions.sort();
        let newest = versions
            .iter()
            .rposition(|(_, path)| version_of(path).is_some())?;
        let (_, folder) = versions.swap_remove(newest);
        for (_, left_over) in versions {
            let _ = std::fs::remove_dir_all(left_over);
        }
        let version = version_of(&folder)?;
        Some(InstalledVersion::at(folder, version))
    }

    pub(super) async fn install(
        &self,
        client: &Client,
        release: &Release,
        command: &str,
    ) -> anyhow::Result<Arc<InstalledVersion>> {
        create_private_dir_all(&self.0)?;
        let archive = download(client, release, &self.0).await?;
        let (parent, command) = (self.0.clone(), command.to_owned());
        let name = format!("v{}", release.version.replace(['/', '\\'], "_"));
        let folder = tokio::task::spawn_blocking(move || {
            let unpacked = tempfile::Builder::new()
                .prefix("unpacking-")
                .tempdir_in(&parent)?;
            tar::Archive::new(flate2::read::GzDecoder::new(archive.reopen()?))
                .unpack(unpacked.path())?;
            ensure!(
                unpacked.path().join(&command).is_file(),
                t!(ARCHIVE_WITHOUT_COMMAND, command = command).into_owned()
            );
            let folder = parent.join(name);
            if folder.exists() {
                std::fs::remove_dir_all(&folder)?;
            }
            std::fs::rename(unpacked.keep(), &folder)?;
            Ok(folder)
        })
        .await??;
        let version = release.version.clone();
        Ok(InstalledVersion::at(folder, version))
    }
}

fn version_of(folder: &Path) -> Option<String> {
    let name = folder.file_name()?.to_str()?;
    name.strip_prefix('v').map(str::to_owned)
}

async fn download(
    client: &Client,
    release: &Release,
    folder: &Path,
) -> anyhow::Result<NamedTempFile> {
    let mut answer = client.get(&release.address).send().await?;
    ensure!(
        answer.status().is_success(),
        t!(
            ANSWERED,
            address = release.address,
            status = answer.status()
        )
        .into_owned()
    );
    let archive = tempfile::Builder::new()
        .prefix("downloading-")
        .tempfile_in(folder)?;
    let mut file = tokio::fs::File::from_std(archive.reopen()?);
    let mut sum = Sha256::new();
    while let Some(part) = answer
        .chunk()
        .await
        .with_context(|| release.address.clone())?
    {
        sum.update(&part);
        file.write_all(&part).await?;
    }
    file.shutdown().await?;
    ensure!(
        hex::encode(sum.finalize()).eq_ignore_ascii_case(&release.sha256),
        t!(WRONG_CHECKSUM).into_owned()
    );
    Ok(archive)
}
