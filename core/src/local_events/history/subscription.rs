use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use acpc_protocol::events::SessionEvent;
use anyhow::ensure;
use tokio::sync::broadcast;
use uuid::Uuid;

use crate::local_events::LocalEventStore;

const PAGE_LIMIT: usize = 256;
const FALLBACK_INTERVAL: Duration = Duration::from_secs(1);

pub struct EventSubscription {
    store: LocalEventStore,
    logical_session_id: Uuid,
    cursor: i64,
    pending: VecDeque<SessionEvent>,
    receiver: broadcast::Receiver<Arc<[SessionEvent]>>,
    through: i64,
    catch_up: bool,
}

impl EventSubscription {
    pub(crate) fn new(
        store: LocalEventStore,
        logical_session_id: Uuid,
        after_seq: i64,
        receiver: broadcast::Receiver<Arc<[SessionEvent]>>,
    ) -> anyhow::Result<Self> {
        ensure!(after_seq >= 0, "subscription cursor must not be negative");
        Ok(Self {
            store,
            logical_session_id,
            cursor: after_seq,
            pending: VecDeque::new(),
            receiver,
            through: after_seq,
            catch_up: false,
        })
    }

    pub(crate) fn fill_initial(&mut self, head: i64) {
        self.through = head;
    }

    pub async fn next_batch(&mut self) -> anyhow::Result<Arc<[SessionEvent]>> {
        loop {
            if !self.pending.is_empty() {
                return Ok(self.take_pending());
            }
            if self.cursor < self.through {
                let before = self.cursor;
                let batch = self.replay_batch().await?;
                ensure!(
                    self.cursor > before && !batch.is_empty(),
                    "session history stopped advancing"
                );
                return Ok(batch);
            }
            if self.catch_up {
                let batch = self.replay_batch().await?;
                if batch.is_empty() {
                    self.catch_up = false;
                } else {
                    self.pending.extend(batch.iter().cloned());
                }
                continue;
            }
            let fallback =
                self.store.data_dir().is_some() && !self.store.owns_lease(self.logical_session_id);
            if fallback {
                tokio::select! {
                    received = self.receiver.recv() => {
                        match received {
                            Ok(batch) => {
                                if let Some(batch) = self.accept_broadcast(batch).await? {
                                    return Ok(batch);
                                }
                            }
                            Err(broadcast::error::RecvError::Lagged(_)) => {
                                self.catch_up = true;
                            }
                            Err(broadcast::error::RecvError::Closed) => {
                                self.replay_pending().await?;
                                if self.pending.is_empty() {
                                    tokio::time::sleep(FALLBACK_INTERVAL).await;
                                }
                            }
                        }
                    }
                    _ = tokio::time::sleep(FALLBACK_INTERVAL) => {
                        self.replay_pending().await?;
                    }
                }
            } else {
                match self.receiver.recv().await {
                    Ok(batch) => {
                        if let Some(batch) = self.accept_broadcast(batch).await? {
                            return Ok(batch);
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        self.catch_up = true;
                    }
                    Err(broadcast::error::RecvError::Closed) => {
                        self.replay_pending().await?;
                        if self.pending.is_empty() {
                            tokio::time::sleep(FALLBACK_INTERVAL).await;
                        }
                    }
                }
            }
        }
    }

    fn take_pending(&mut self) -> Arc<[SessionEvent]> {
        let count = self.pending.len().min(PAGE_LIMIT);
        self.pending.drain(..count).collect::<Vec<_>>().into()
    }

    async fn replay_pending(&mut self) -> anyhow::Result<()> {
        let batch = self.replay_batch().await?;
        self.pending.extend(batch.iter().cloned());
        if batch.is_empty() {
            tokio::task::yield_now().await;
        }
        Ok(())
    }

    async fn replay_batch(&mut self) -> anyhow::Result<Arc<[SessionEvent]>> {
        let events = self
            .store
            .replay(self.logical_session_id, self.cursor)
            .await?;
        let mut committed = Vec::with_capacity(events.len());
        for event in events {
            ensure!(
                event.logical_session_id == self.logical_session_id && event.seq == self.cursor + 1,
                "non-contiguous history"
            );
            self.cursor = event.seq;
            committed.push(event);
        }
        Ok(committed.into())
    }

    async fn accept_broadcast(
        &mut self,
        batch: Arc<[SessionEvent]>,
    ) -> anyhow::Result<Option<Arc<[SessionEvent]>>> {
        let mut accepted = Vec::new();
        for event in batch.iter() {
            ensure!(
                event.logical_session_id == self.logical_session_id,
                "wrong session in history broadcast"
            );
            if event.seq <= self.cursor {
                continue;
            }
            if event.seq != self.cursor + 1 {
                self.catch_up = true;
                if accepted.is_empty() {
                    return Ok(None);
                }
                return Ok(Some(accepted.into()));
            }
            self.cursor = event.seq;
            accepted.push(event.clone());
        }
        if accepted.is_empty() {
            Ok(None)
        } else {
            Ok(Some(accepted.into()))
        }
    }
}
