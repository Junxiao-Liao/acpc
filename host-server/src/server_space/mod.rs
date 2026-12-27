mod disk;
mod limits;
mod size_watch;
mod strings;
mod used;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use axum::http::StatusCode;
use rust_i18n::t;
use tokio::sync::watch;
use uuid::Uuid;

use self::strings::{CHAT_FULL, DISK_FULL, EVERYBODY_FULL, PERSON_FULL};
use self::used::UsedSpace;
use crate::cloud_catalog::server_records::ServerRecords;
use crate::{ApiError, DetailedError};

pub(crate) use disk::Disk;
pub(crate) use limits::SpaceLimits;
pub(crate) use size_watch::{SizeWatch, WatchedFolder};

pub(crate) const BYTES_PER_MB: u64 = 1024 * 1024;

#[derive(Clone)]
pub(crate) struct ServerSpace(Arc<Space>);

struct Space {
    records: Option<ServerRecords>,
    data: PathBuf,
    agents: OnceLock<PathBuf>,
    backups: OnceLock<PathBuf>,
    limits: watch::Sender<SpaceLimits>,
    used: Mutex<Option<UsedSpace>>,
}

#[derive(Clone)]
pub(crate) struct Room {
    pub most_bytes: u64,
    pub full: Option<String>,
}

pub(crate) struct SpaceReport {
    pub disk: Disk,
    pub limits: SpaceLimits,
    pub people: BTreeMap<String, u64>,
    pub parts: Vec<(&'static str, u64)>,
}

struct Level {
    used: u64,
    limit_mb: u64,
    full: &'static str,
}

impl Level {
    fn left(&self) -> u64 {
        (self.limit_mb * BYTES_PER_MB).saturating_sub(self.used)
    }
}

impl ServerSpace {
    pub(crate) async fn open(
        records: Option<ServerRecords>,
        data: PathBuf,
    ) -> anyhow::Result<Self> {
        let disk = Disk::of(&data);
        let limits = match &records {
            Some(records) => SpaceLimits::read(records, disk).await,
            None => Ok(SpaceLimits::usual(disk)),
        };
        let limits = limits.map_err(|error| anyhow::anyhow!(crate::localized_text(error.1)))?;
        Ok(Self(Arc::new(Space {
            records,
            data,
            agents: OnceLock::new(),
            backups: OnceLock::new(),
            limits: watch::Sender::new(limits),
            used: Mutex::default(),
        })))
    }

    pub(crate) fn count_agents_in(&self, folder: &Path) {
        let _ = self.0.agents.set(folder.to_path_buf());
    }

    pub(crate) fn count_backups_in(&self, folder: PathBuf) {
        let _ = self.0.backups.set(folder);
    }

    pub(crate) fn backups(&self) -> Option<&Path> {
        self.0.backups.get().map(PathBuf::as_path)
    }

    pub(crate) fn limits(&self) -> SpaceLimits {
        *self.0.limits.borrow()
    }

    pub(crate) async fn change_limits(&self, limits: SpaceLimits) -> Result<(), DetailedError> {
        limits.check()?;
        limits.save(self.records()?).await?;
        self.0.limits.send_replace(limits);
        Ok(())
    }

    pub(crate) fn disk(&self) -> Disk {
        Disk::of(self.0.agents.get().unwrap_or(&self.0.data))
    }

    pub(crate) async fn room_for_chat(&self, owner: &str, chat: Uuid) -> Result<Room, ApiError> {
        if !self.used().as_ref().is_some_and(UsedSpace::is_recent) {
            self.measure().await?;
        }
        let workspaces = self.workspaces();
        let in_chat =
            used::space_of_chat(self.records()?, workspaces.as_deref(), owner, chat).await?;
        let people = match self.used().as_mut() {
            Some(used) => {
                used.remember_chat(owner, chat, in_chat);
                used.by_person()
            }
            None => BTreeMap::new(),
        };
        let of_chat = Level {
            used: in_chat,
            limit_mb: self.limits().chat_mb,
            full: CHAT_FULL,
        };
        let levels = std::iter::once(of_chat).chain(self.levels_above(&people, owner));
        Ok(self.room(in_chat, levels))
    }

    pub(crate) async fn require_room_for_file(
        &self,
        owner: &str,
        bytes: usize,
    ) -> Result<(), DetailedError> {
        let people = self.measure().await?;
        let bytes = u64::try_from(bytes).unwrap_or(u64::MAX);
        let levels = self.levels_above(&people, owner).map(|level| Level {
            used: level.used.saturating_add(bytes),
            ..level
        });
        match self.room(0, levels.into_iter()).full {
            Some(reason) => Err(DetailedError(StatusCode::INSUFFICIENT_STORAGE, reason)),
            None => Ok(()),
        }
    }

    async fn measure(&self) -> Result<BTreeMap<String, u64>, ApiError> {
        let workspaces = self.workspaces();
        let used = UsedSpace::measure(self.records()?, workspaces.as_deref()).await?;
        let people = used.by_person();
        *self.used() = Some(used);
        Ok(people)
    }

    fn used(&self) -> MutexGuard<'_, Option<UsedSpace>> {
        self.0.used.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) async fn report(&self) -> Result<SpaceReport, ApiError> {
        let people = self.measure().await?;
        let mut parts = vec![("texts", used::space_of(self.0.data.clone()).await)];
        if let Some(agents) = self.0.agents.get() {
            for (name, folder) in [
                ("chat_files", "workspaces"),
                ("harnesses", "harnesses"),
                ("temporary", "temporary"),
            ] {
                parts.push((name, used::space_of(agents.join(folder)).await));
            }
        }
        if let Some(backups) = self.backups() {
            parts.push(("backups", used::space_of(backups.to_owned()).await));
        }
        Ok(SpaceReport {
            disk: self.disk(),
            limits: self.limits(),
            people,
            parts,
        })
    }

    fn levels_above(&self, people: &BTreeMap<String, u64>, owner: &str) -> [Level; 2] {
        let limits = self.limits();
        [
            Level {
                used: people.get(owner).copied().unwrap_or(0),
                limit_mb: limits.person_mb,
                full: PERSON_FULL,
            },
            Level {
                used: people.values().sum(),
                limit_mb: limits.everybody_mb,
                full: EVERYBODY_FULL,
            },
        ]
    }

    fn room(&self, used: u64, levels: impl Iterator<Item = Level>) -> Room {
        let on_disk = self.disk().left();
        let mut left = on_disk;
        let mut full = (on_disk == 0).then(|| t!(DISK_FULL).into_owned());
        for level in levels {
            left = left.min(level.left());
            if level.left() == 0 && full.is_none() {
                full = Some(t!(level.full, limit = level.limit_mb).into_owned());
            }
        }
        Room {
            most_bytes: used.saturating_add(left),
            full,
        }
    }

    fn records(&self) -> Result<&ServerRecords, ApiError> {
        self.0
            .records
            .as_ref()
            .ok_or_else(crate::cloud_catalog::unavailable)
    }

    fn workspaces(&self) -> Option<PathBuf> {
        Some(self.0.agents.get()?.join("workspaces"))
    }
}
