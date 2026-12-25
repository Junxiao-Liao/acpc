use acpc_protocol::events::SessionEvent;
use acpc_protocol::remote_work::RemoteWorkSummary;
use axum::http::StatusCode;
use tokio::sync::watch;
use uuid::Uuid;

use crate::ApiError;
use crate::remote_works::history::BridgeSnapshot;
use crate::remote_works::store::{
    RemoteWorks, replay_events, replay_source_of, snapshot_bridged_state,
};
use crate::remote_works::strings::REMOTE_WORK_NOT_FOUND;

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
        works
            .get(&id)
            .filter(|entry| entry.owner == owner)
            .map(|entry| entry.summary.clone())
            .ok_or(ApiError(StatusCode::NOT_FOUND, REMOTE_WORK_NOT_FOUND))
    }

    pub(crate) async fn replay(
        &self,
        owner: &str,
        id: Uuid,
        after_seq: i64,
    ) -> Result<Vec<SessionEvent>, ApiError> {
        let source = {
            let works = self.inner.works.lock().await;
            let entry = works
                .get(&id)
                .filter(|entry| entry.owner == owner)
                .ok_or(ApiError(StatusCode::NOT_FOUND, REMOTE_WORK_NOT_FOUND))?;
            replay_source_of(entry)
        };
        replay_events(source, id, after_seq).await
    }

    pub(crate) async fn snapshot(&self, owner: &str, id: Uuid) -> Result<BridgeSnapshot, ApiError> {
        let state = {
            let works = self.inner.works.lock().await;
            let entry = works
                .get(&id)
                .filter(|entry| entry.owner == owner)
                .ok_or(ApiError(StatusCode::NOT_FOUND, REMOTE_WORK_NOT_FOUND))?;
            snapshot_bridged_state(entry)?
        };
        let history = state.history.lock().await;
        Ok(history.snapshot(id))
    }

    pub(crate) async fn stream_handles(
        &self,
        owner: &str,
        id: Uuid,
    ) -> Result<(watch::Receiver<()>, watch::Receiver<bool>), ApiError> {
        let works = self.inner.works.lock().await;
        let entry = works
            .get(&id)
            .filter(|entry| entry.owner == owner)
            .ok_or(ApiError(StatusCode::NOT_FOUND, REMOTE_WORK_NOT_FOUND))?;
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
