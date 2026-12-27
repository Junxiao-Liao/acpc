use std::collections::HashSet;
use std::time::Duration;

use uuid::Uuid;

use super::database::{LocalEventStore, now_ms};
use crate::db::{value_as_i64, value_as_string};
use crate::registry::StorageSettings;

const RETENTION_INTERVAL_MS: i64 = 24 * 60 * 60 * 1000;
const RETENTION_START_DELAY: Duration = Duration::from_secs(5);
const RETENTION_POLL_INTERVAL: Duration = Duration::from_secs(60 * 60);
const DAY_MS: u64 = 24 * 60 * 60 * 1000;

struct SessionAgeRow {
    id: Uuid,
    last_activity_ms: i64,
}

struct SessionStorageRow {
    id: Uuid,
    bytes: u64,
}

impl LocalEventStore {
    pub fn spawn_retention_maintenance(&self) -> tokio::task::JoinHandle<()> {
        let store = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(RETENTION_START_DELAY).await;
            loop {
                let _ = store.run_retention_maintenance().await;
                tokio::time::sleep(RETENTION_POLL_INTERVAL).await;
            }
        })
    }

    pub async fn run_retention_maintenance(&self) -> anyhow::Result<()> {
        if self.data_dir().is_none() {
            return Ok(());
        }
        let settings = self.load_settings().await?;
        let storage = settings.storage;
        if storage.max_sessions == 0
            && storage.max_session_age_days == 0
            && storage.max_db_bytes == 0
        {
            return Ok(());
        }
        self.flush_pending_writes().await?;
        let now = now_ms()?;
        if !self.claim_retention_run(now).await? {
            return Ok(());
        }
        let mut pruned = self.prune_count_and_age(&storage, now).await?;
        if storage.max_db_bytes > 0 {
            pruned += self.prune_oversized(&storage).await?;
        }
        if pruned > 0 {
            self.checkpoint_wal().await;
        }
        Ok(())
    }

    async fn claim_retention_run(&self, now: i64) -> anyhow::Result<bool> {
        let threshold = now.saturating_sub(RETENTION_INTERVAL_MS);
        self.write_exclusively(async move |mut db| {
            let updated = toasty::sql::statement(
                "UPDATE local_settings SET storage_last_gc_ms = ?1 WHERE id = 1 AND storage_last_gc_ms <= ?2",
            )
            .bind(now)
            .bind(threshold)
            .exec(&mut db)
            .await?;
            Ok(updated > 0)
        })
        .await
    }

    async fn prune_count_and_age(
        &self,
        storage: &StorageSettings,
        now: i64,
    ) -> anyhow::Result<usize> {
        let rows = self.session_age_rows().await?;
        let mut selected = HashSet::new();
        if storage.max_session_age_days > 0 {
            let age_ms = i64::try_from(storage.max_session_age_days.saturating_mul(DAY_MS))
                .unwrap_or(i64::MAX);
            let cutoff = now.saturating_sub(age_ms);
            for row in &rows {
                if row.last_activity_ms < cutoff {
                    selected.insert(row.id);
                }
            }
        }
        if storage.max_sessions > 0 {
            let keep = usize::try_from(storage.max_sessions).unwrap_or(usize::MAX);
            for row in rows.iter().skip(keep.min(rows.len())) {
                selected.insert(row.id);
            }
        }
        let candidates: Vec<Uuid> = rows
            .iter()
            .rev()
            .filter(|row| selected.contains(&row.id))
            .map(|row| row.id)
            .collect();
        self.delete_inactive_candidates(candidates).await
    }

    async fn prune_oversized(&self, storage: &StorageSettings) -> anyhow::Result<usize> {
        let size = self.database_used_bytes().await?;
        let excess = size.saturating_sub(storage.max_db_bytes);
        if excess == 0 {
            return Ok(0);
        }
        let rows = self.session_storage_rows().await?;
        let mut estimated = 0u64;
        let mut candidates = Vec::new();
        for row in rows {
            candidates.push(row.id);
            estimated = estimated.saturating_add(row.bytes);
            if estimated >= excess {
                break;
            }
        }
        self.delete_inactive_candidates(candidates).await
    }

    async fn delete_inactive_candidates(&self, candidates: Vec<Uuid>) -> anyhow::Result<usize> {
        let mut deleted = 0usize;
        for id in candidates {
            if self.delete_inactive_session(id).await? {
                deleted += 1;
            }
        }
        Ok(deleted)
    }

    async fn delete_inactive_session(&self, id: Uuid) -> anyhow::Result<bool> {
        if self.owns_lease(id) {
            return Ok(false);
        }
        let Some(lease) = self.try_claim_for_removal(id).await? else {
            return Ok(false);
        };
        let deleted = self.delete_session_flushed(id).await;
        drop(lease);
        deleted
    }

    async fn session_age_rows(&self) -> anyhow::Result<Vec<SessionAgeRow>> {
        let mut db = self.db();
        let rows = toasty::sql::query(
            "SELECT logical_session_id, last_activity_ms FROM sessions ORDER BY last_activity_ms DESC, created_at_ms DESC, logical_session_id DESC",
        )
        .exec(&mut db)
        .await?;
        let mut sessions = Vec::with_capacity(rows.len());
        for row in &rows {
            let field = |index: usize| {
                let record = row.as_record()?;
                record.fields.get(index)
            };
            let id = value_as_string(
                field(0).ok_or_else(|| anyhow::anyhow!("session row is missing its id"))?,
            )
            .ok_or_else(|| anyhow::anyhow!("session id is not text"))?;
            let last_activity_ms = value_as_i64(
                field(1).ok_or_else(|| anyhow::anyhow!("session row is missing its timestamp"))?,
            )
            .ok_or_else(|| anyhow::anyhow!("session timestamp is not an integer"))?;
            sessions.push(SessionAgeRow {
                id: Uuid::parse_str(&id)?,
                last_activity_ms,
            });
        }
        Ok(sessions)
    }

    async fn session_storage_rows(&self) -> anyhow::Result<Vec<SessionStorageRow>> {
        let mut db = self.db();
        let rows = toasty::sql::query(
            "SELECT s.logical_session_id, COALESCE((SELECT SUM(LENGTH(CAST(e.payload AS BLOB))) FROM session_events e WHERE e.logical_session_id = s.logical_session_id), 0) + COALESCE((SELECT LENGTH(CAST(c.state_json AS BLOB)) + LENGTH(CAST(c.facts_json AS BLOB)) FROM session_history_checkpoints c WHERE c.logical_session_id = s.logical_session_id), 0) FROM sessions s ORDER BY s.last_activity_ms ASC, s.created_at_ms ASC, s.logical_session_id ASC",
        )
        .exec(&mut db)
        .await?;
        let mut sessions = Vec::with_capacity(rows.len());
        for row in &rows {
            let field = |index: usize| {
                let record = row.as_record()?;
                record.fields.get(index)
            };
            let id = value_as_string(
                field(0).ok_or_else(|| anyhow::anyhow!("session row is missing its id"))?,
            )
            .ok_or_else(|| anyhow::anyhow!("session id is not text"))?;
            let bytes = value_as_i64(
                field(1).ok_or_else(|| anyhow::anyhow!("session row is missing its size"))?,
            )
            .ok_or_else(|| anyhow::anyhow!("session size is not an integer"))?;
            sessions.push(SessionStorageRow {
                id: Uuid::parse_str(&id)?,
                bytes: u64::try_from(bytes).unwrap_or(0),
            });
        }
        Ok(sessions)
    }

    async fn database_used_bytes(&self) -> anyhow::Result<u64> {
        let pages = self.database_pragma("page_count").await?;
        let free_pages = self.database_pragma("freelist_count").await?;
        let page_size = self.database_pragma("page_size").await?;
        Ok(pages.saturating_sub(free_pages).saturating_mul(page_size))
    }

    async fn database_pragma(&self, name: &str) -> anyhow::Result<u64> {
        let mut db = self.db();
        let rows = toasty::sql::query(format!("PRAGMA {name}"))
            .exec(&mut db)
            .await?;
        rows.first()
            .and_then(|row| row.as_record())
            .and_then(|record| record.fields.first())
            .and_then(value_as_i64)
            .and_then(|value| u64::try_from(value).ok())
            .ok_or_else(|| anyhow::anyhow!("database did not report {name}"))
    }
}
