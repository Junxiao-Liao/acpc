use std::collections::BTreeMap;

use acpc_protocol::remote_work::RemoteWorkSummary;
use axum::http::StatusCode;
use tokio::sync::watch;
use uuid::Uuid;

use crate::ApiError;
use crate::remote_works::history::BridgeSnapshot;
use crate::remote_works::store::{RemoteWorks, Replay, WorkEntry};
use crate::remote_works::stored_event::StoredEvent;
use crate::remote_works::strings::{BRIDGE_SNAPSHOT_UNAVAILABLE, REMOTE_WORK_NOT_FOUND};

impl RemoteWorks {
    pub(crate) async fn list(&self, owner: &str) -> Vec<RemoteWorkSummary> {
        let works = self.inner.works.lock().await;
        let mut items: Vec<RemoteWorkSummary> = works
            .values()
            .filter(|entry| entry.owner == owner)
            .map(|entry| entry.summary.clone())
            .collect();
        items.sort_by_key(|item| std::cmp::Reverse((item.last_activity_ms, item.created_at_ms)));
        items
    }

    pub(crate) async fn summary(
        &self,
        owner: &str,
        id: Uuid,
    ) -> Result<RemoteWorkSummary, ApiError> {
        let works = self.inner.works.lock().await;
        Ok(owned_entry(&works, owner, id)?.summary.clone())
    }

    pub(crate) async fn replay(
        &self,
        owner: &str,
        id: Uuid,
        after_seq: i64,
    ) -> Result<Vec<StoredEvent>, ApiError> {
        let replay = {
            let works = self.inner.works.lock().await;
            Replay::of(owned_entry(&works, owner, id)?, after_seq)
        };
        replay.events(id, after_seq).await
    }

    pub(crate) async fn snapshot(
        &self,
        owner: &str,
        id: Uuid,
        before: Option<i64>,
    ) -> Result<BridgeSnapshot, ApiError> {
        let works = self.inner.works.lock().await;
        owned_entry(&works, owner, id)?
            .backend
            .bridged()
            .map(|bridged| bridged.history.page(id, before))
            .ok_or(ApiError(StatusCode::NOT_FOUND, BRIDGE_SNAPSHOT_UNAVAILABLE))
    }

    pub(crate) async fn stream_handles(
        &self,
        owner: &str,
        id: Uuid,
    ) -> Result<(watch::Receiver<()>, watch::Receiver<bool>), ApiError> {
        let works = self.inner.works.lock().await;
        let entry = owned_entry(&works, owner, id)?;
        Ok((entry.changes.subscribe(), entry.closed.subscribe()))
    }

    pub(crate) async fn close(&self, owner: &str, id: Uuid) -> Result<(), ApiError> {
        let entry = {
            let mut works = self.inner.works.lock().await;
            if works.get(&id).is_some_and(|entry| entry.owner == owner) {
                works.remove(&id)
            } else {
                None
            }
        };
        let Some(entry) = entry else {
            return Err(ApiError(StatusCode::NOT_FOUND, REMOTE_WORK_NOT_FOUND));
        };
        entry.stop().await;
        self.notify_live(owner);
        Ok(())
    }
}

fn owned_entry<'works>(
    works: &'works BTreeMap<Uuid, WorkEntry>,
    owner: &str,
    id: Uuid,
) -> Result<&'works WorkEntry, ApiError> {
    works
        .get(&id)
        .filter(|entry| entry.owner == owner)
        .ok_or(ApiError(StatusCode::NOT_FOUND, REMOTE_WORK_NOT_FOUND))
}
