use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use acpc_core::private_fs::{create_private_dir_all, keep_on_disk};
use anyhow::{Context, ensure};
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use rust_i18n::t;
use time::OffsetDateTime;

use super::services::{SERVER, Services};
use super::strings::{
    BACKUP_FAILED, CURRENT_DATA_KEPT, CURRENT_DATA_NOT_KEPT, LOG_BACKED_UP, NOT_A_BACKUP, RESTORED,
};
use super::{ServerFolder, say};
use crate::cloud_catalog::server_records::ServerRecords;
use crate::server_log;

const KEPT_BACKUPS: usize = 5;
const TIME_BETWEEN_BACKUPS: Duration = Duration::from_secs(24 * 60 * 60);
const TIME_BETWEEN_LOOKS: Duration = Duration::from_secs(60 * 60);
const TIME_TO_NEXT_NAME: Duration = Duration::from_millis(100);
const ENDING: &str = ".tar.gz";
const DATABASE: &str = "data/cloud.sqlite3";

fn settings_files(server: &ServerFolder) -> [PathBuf; 5] {
    [
        server.settings_file(),
        server.auth_config(),
        server.agents_config(),
        server.secrets(),
        server.tunnel_token(),
    ]
}

fn name_of_now() -> String {
    let now = OffsetDateTime::from(SystemTime::now());
    format!(
        "{:04}-{:02}-{:02}T{:02}-{:02}-{:02}Z{ENDING}",
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour(),
        now.minute(),
        now.second()
    )
}

fn free_place(folder: &Path) -> PathBuf {
    loop {
        let place = folder.join(name_of_now());
        if !place.exists() {
            return place;
        }
        std::thread::sleep(TIME_TO_NEXT_NAME);
    }
}

fn all_backups(folder: &Path) -> Vec<PathBuf> {
    let mut backups: Vec<_> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.to_string_lossy().ends_with(ENDING))
        .collect();
    backups.sort();
    backups
}

pub(crate) fn newest_backup(folder: &Path) -> Option<SystemTime> {
    let newest = all_backups(folder).pop()?;
    newest.metadata().ok()?.modified().ok()
}

async fn back_up(server: &ServerFolder, records: &ServerRecords) -> anyhow::Result<PathBuf> {
    let folder = server.backups();
    create_private_dir_all(&folder)?;
    let copy = tempfile::Builder::new()
        .prefix("copying-")
        .tempdir_in(&folder)?;
    let database = copy.path().join("database");
    records.copy_into(&database).await?;
    let server = server.clone();
    tokio::task::spawn_blocking(move || {
        let file = tempfile::Builder::new()
            .prefix("packing-")
            .tempfile_in(&folder)?;
        let mut archive = tar::Builder::new(GzEncoder::new(file, Compression::fast()));
        archive.append_path_with_name(&database, DATABASE)?;
        for path in settings_files(&server).iter().filter(|path| path.exists()) {
            archive.append_path_with_name(path, path.strip_prefix(server.path())?)?;
        }
        let file = archive.into_inner()?.finish()?;
        keep_on_disk(file.as_file())?;
        let backup = free_place(&folder);
        file.persist_noclobber(&backup)?;
        let backups = all_backups(&folder);
        let old = backups.len().saturating_sub(KEPT_BACKUPS);
        for path in backups.iter().take(old) {
            std::fs::remove_file(path)?;
        }
        drop(copy);
        Ok(backup)
    })
    .await?
}

pub(super) async fn back_up_stopped(server: &ServerFolder) -> anyhow::Result<PathBuf> {
    let records = ServerRecords::of_database(&server.database()).await?;
    back_up(server, &records).await
}

pub(crate) async fn back_up_daily(server: ServerFolder, records: ServerRecords) {
    loop {
        let age = newest_backup(&server.backups()).and_then(|made| made.elapsed().ok());
        if age.is_none_or(|age| age >= TIME_BETWEEN_BACKUPS) {
            match back_up(&server, &records).await {
                Ok(_) => server_log::write_event(&t!(LOG_BACKED_UP)),
                Err(error) => {
                    server_log::write_failure(&t!(BACKUP_FAILED), &format!("{error:#}"));
                }
            }
        }
        tokio::time::sleep(TIME_BETWEEN_LOOKS).await;
    }
}

pub(super) async fn put_back(
    server: &ServerFolder,
    backup: std::fs::File,
    name: &Path,
) -> anyhow::Result<()> {
    let (server, name) = (server.clone(), name.to_owned());
    tokio::task::spawn_blocking(move || {
        let not_a_backup = || t!(NOT_A_BACKUP, path = name.display()).into_owned();
        let unpacked = tempfile::Builder::new()
            .prefix("restoring-")
            .tempdir_in(server.path())?;
        tar::Archive::new(GzDecoder::new(backup))
            .unpack(unpacked.path())
            .with_context(not_a_backup)?;
        ensure!(unpacked.path().join(DATABASE).is_file(), not_a_backup());
        let before = unpacked.path().join("data-before");
        if server.data().exists() {
            std::fs::rename(server.data(), before)?;
        }
        create_private_dir_all(&server.data())?;
        std::fs::rename(unpacked.path().join(DATABASE), server.database())?;
        for path in settings_files(&server) {
            let restored = unpacked.path().join(path.strip_prefix(server.path())?);
            if restored.is_file() {
                std::fs::rename(restored, path)?;
            }
        }
        Ok(())
    })
    .await?
}

async fn exchange(server: &ServerFolder, backup: &Path) -> anyhow::Result<()> {
    let file = std::fs::File::open(backup)
        .with_context(|| t!(NOT_A_BACKUP, path = backup.display()).into_owned())?;
    if server.database().exists() {
        let current = back_up_stopped(server).await.with_context(|| {
            t!(CURRENT_DATA_NOT_KEPT, path = server.data().display()).into_owned()
        })?;
        say(&t!(CURRENT_DATA_KEPT, path = current.display()));
    }
    put_back(server, file, backup).await
}

pub async fn restore(server: &ServerFolder, backup: &Path) -> anyhow::Result<()> {
    let settings = server.settings().await?;
    let services = Services::find()?;
    services.stop(SERVER).await?;
    let restored = exchange(server, backup).await;
    services.start(SERVER).await?;
    restored?;
    services.wait_for_server(settings.port).await?;
    say(&t!(RESTORED, path = backup.display()));
    Ok(())
}
