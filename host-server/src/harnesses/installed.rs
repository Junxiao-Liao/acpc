use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use acpc_core::private_fs::{create_private_dir_all, write_private_file};
use anyhow::ensure;
use reqwest::Client;
use rust_i18n::t;

use super::accepted_keys::AnnouncedProvider;
use super::strings::ARCHIVE_WITHOUT_COMMAND;
use crate::downloads::{Release, download, unpack};

const ANNOUNCED_PROVIDERS: &str = ".acpc-providers.json";

pub(crate) struct InstalledVersion {
    pub version: String,
    pub folder: PathBuf,
    announced: OnceLock<Vec<AnnouncedProvider>>,
    replaced: std::sync::atomic::AtomicBool,
}

impl InstalledVersion {
    fn at(folder: PathBuf, version: String) -> Arc<Self> {
        let announced = std::fs::read(folder.join(ANNOUNCED_PROVIDERS))
            .ok()
            .and_then(|text| serde_json::from_slice::<Vec<AnnouncedProvider>>(&text).ok())
            .map_or_else(OnceLock::new, OnceLock::from);
        Arc::new(Self {
            version,
            announced,
            folder,
            replaced: std::sync::atomic::AtomicBool::new(false),
        })
    }

    pub(super) fn announced(&self) -> Option<&[AnnouncedProvider]> {
        self.announced.get().map(Vec::as_slice)
    }

    pub(super) fn keep_announced(&self, providers: Vec<AnnouncedProvider>) -> anyhow::Result<()> {
        let text = serde_json::to_vec(&providers)?;
        write_private_file(&self.folder.join(ANNOUNCED_PROVIDERS), &text)?;
        let _ = self.announced.set(providers);
        Ok(())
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
            unpack(&archive, unpacked.path())?;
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
