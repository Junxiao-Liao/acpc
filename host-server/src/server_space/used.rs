use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use uuid::Uuid;

use crate::ApiError;
use crate::cloud_catalog::server_records::ServerRecords;

const TIME_UNTIL_MEASURED_AGAIN: Duration = Duration::from_secs(5 * 60);

pub(super) struct UsedSpace {
    measured_at: Instant,
    chats: BTreeMap<Uuid, (String, u64)>,
    project_files: BTreeMap<String, u64>,
}

pub(super) async fn space_of(folder: PathBuf) -> u64 {
    let measuring = move || acpc_core::private_fs::space_taken(&folder);
    tokio::task::spawn_blocking(measuring).await.unwrap_or(0)
}

pub(super) async fn space_of_chat(
    records: &ServerRecords,
    workspaces: Option<&Path>,
    owner: &str,
    chat: Uuid,
) -> Result<u64, ApiError> {
    let texts: u64 = records
        .sizes_of_events(owner, chat)
        .await?
        .into_iter()
        .sum();
    let files = match workspaces {
        Some(workspaces) => space_of(workspaces.join(chat.to_string())).await,
        None => 0,
    };
    Ok(texts + files)
}

impl UsedSpace {
    pub(super) async fn measure(
        records: &ServerRecords,
        workspaces: Option<&Path>,
    ) -> Result<Self, ApiError> {
        let mut chats = BTreeMap::new();
        for (owner, chat) in records.owners_of_chats().await? {
            let bytes = space_of_chat(records, workspaces, &owner, chat).await?;
            chats.insert(chat, (owner, bytes));
        }
        let mut project_files: BTreeMap<String, u64> = BTreeMap::new();
        for (owner, bytes) in records.sizes_of_project_files().await? {
            *project_files.entry(owner).or_default() += bytes;
        }
        Ok(Self {
            measured_at: Instant::now(),
            chats,
            project_files,
        })
    }

    pub(super) fn is_recent(&self) -> bool {
        self.measured_at.elapsed() < TIME_UNTIL_MEASURED_AGAIN
    }

    pub(super) fn remember_chat(&mut self, owner: &str, chat: Uuid, bytes: u64) {
        self.chats.insert(chat, (owner.to_owned(), bytes));
    }

    pub(super) fn by_person(&self) -> BTreeMap<String, u64> {
        let mut people = self.project_files.clone();
        for (owner, bytes) in self.chats.values() {
            *people.entry(owner.clone()).or_default() += bytes;
        }
        people
    }
}
