use acpc_protocol::orchestration::FailureKind;
use std::sync::Arc;

use acpc_protocol::events::SessionEvent;
use tokio::sync::watch;
use tokio_util::task::AbortOnDropHandle;

use super::{Failure, LocalEventStore, Uuid, writer};
use crate::local_events::UnsavedHistory;

type CommittedEvents = Arc<[SessionEvent]>;

impl LocalEventStore {
    pub fn storage_problem(&self) -> watch::Receiver<Option<String>> {
        self.write_status.storage_problem()
    }

    pub async fn give_up_waiting(&self, session: Option<Uuid>) -> Vec<UnsavedHistory> {
        writer::send_give_up(&self.writer_tx, session).await
    }

    pub fn give_up_waiting_soon(&self) -> AbortOnDropHandle<()> {
        let store = self.clone();
        AbortOnDropHandle::new(tokio::spawn(async move {
            tokio::time::sleep(writer::WAIT_AT_THE_END).await;
            store.wait_for_storage_problem().await;
            store.give_up_waiting(None).await;
        }))
    }

    pub async fn finish_writing(&self) -> Vec<UnsavedHistory> {
        let flushed = writer::send_flush(&self.writer_tx);
        let in_time = tokio::time::timeout(writer::WAIT_AT_THE_END, flushed).await;
        let unsaved = match in_time {
            Ok(_) => Vec::new(),
            Err(_) => self.give_up_waiting(None).await,
        };
        self.checkpoint_wal().await;
        unsaved
    }

    pub async fn flush_pending_writes(&self) -> anyhow::Result<()> {
        self.unless_storage_fails(writer::send_flush(&self.writer_tx))
            .await
    }

    pub(crate) async fn wait_for_storage_problem(&self) {
        let _ = self.storage_problem().wait_for(Option::is_some).await;
    }

    pub(crate) async fn see_written(
        &self,
        written: impl Future<Output = anyhow::Result<CommittedEvents>> + Send + 'static,
        then: impl FnOnce(CommittedEvents) + Send + 'static,
    ) {
        let seen = tokio::spawn(async move {
            then(written.await?);
            anyhow::Ok(())
        });
        let _ = self.unless_storage_fails(async { seen.await? }).await;
    }

    pub(crate) async fn unless_storage_fails<T>(
        &self,
        operation: impl Future<Output = anyhow::Result<T>>,
    ) -> anyhow::Result<T> {
        let mut problem = self.storage_problem();
        problem.mark_unchanged();
        tokio::select! {
            biased;
            result = operation => result,
            message = next_problem(&mut problem) => Err(Failure::error(FailureKind::HistoryNotSaved, message)),
        }
    }
}

async fn next_problem(problem: &mut watch::Receiver<Option<String>>) -> String {
    while problem.changed().await.is_ok() {
        let current = problem.borrow_and_update().clone();
        if let Some(message) = current {
            return message;
        }
    }
    std::future::pending().await
}
