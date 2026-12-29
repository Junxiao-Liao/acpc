use super::{
    Arc, Event, EventSubscription, Failure, LocalEventStore, SessionEvent, Uuid, anyhow,
    ends_a_turn, ensure, latest_seq, orm, session_exists, writer,
};
use acpc_protocol::orchestration::FailureKind;

impl LocalEventStore {
    pub async fn append(
        &self,
        logical_session_id: Uuid,
        event: Event,
    ) -> anyhow::Result<SessionEvent> {
        let mut events = self.append_batch(logical_session_id, vec![event]).await?;
        events
            .pop()
            .ok_or_else(|| anyhow!("event batch did not return an event"))
    }

    pub async fn append_batch(
        &self,
        logical_session_id: Uuid,
        events: Vec<Event>,
    ) -> anyhow::Result<Vec<SessionEvent>> {
        let committed = self.start_append(logical_session_id, events).await?.await?;
        if committed.iter().any(ends_a_turn) {
            self.schedule_checkpoint(logical_session_id);
        }
        Ok(committed.to_vec())
    }

    pub(crate) async fn start_append(
        &self,
        logical_session_id: Uuid,
        events: Vec<Event>,
    ) -> anyhow::Result<impl Future<Output = anyhow::Result<Arc<[SessionEvent]>>> + Send + use<>>
    {
        ensure!(
            events
                .iter()
                .all(|event| !matches!(event, Event::SessionCreated)),
            "SessionCreated is only written by create"
        );
        let written = writer::start_boundary(&self.writer_tx, logical_session_id, events)
            .await
            .map_err(|error| history_write_failed(&error))?;
        Ok(async { written.await.map_err(|error| history_write_failed(&error)) })
    }

    pub(crate) fn schedule_checkpoint(&self, logical_session_id: Uuid) {
        if self.data_dir.is_none() {
            return;
        }
        let start = {
            let mut schedules = self
                .checkpoint_schedules
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let schedule = schedules.entry(logical_session_id).or_default();
            if schedule.running {
                schedule.pending = true;
                false
            } else {
                schedule.running = true;
                true
            }
        };
        if !start {
            return;
        }
        let store = self.clone();
        self.history_checkpoints.spawn(async move {
            while store.advance_scheduled_checkpoint(logical_session_id).await {}
        });
    }

    async fn advance_scheduled_checkpoint(&self, logical_session_id: Uuid) -> bool {
        let abandoned = tokio::select! {
            _ = self.advance_checkpoint(logical_session_id) => false,
            () = self.abandon_history_checkpoints.notified() => true,
        };
        let mut schedules = self
            .checkpoint_schedules
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let runs_again = !abandoned
            && schedules
                .get_mut(&logical_session_id)
                .is_some_and(|schedule| std::mem::take(&mut schedule.pending));
        if !runs_again {
            schedules.remove(&logical_session_id);
        }
        runs_again
    }

    pub(crate) fn writer_failure_watch(
        &self,
        logical_session_id: Uuid,
    ) -> tokio::sync::watch::Receiver<Option<String>> {
        self.write_status.failure_watch(logical_session_id)
    }

    pub async fn enqueue_update(
        &self,
        logical_session_id: Uuid,
        event: Event,
    ) -> anyhow::Result<()> {
        writer::send_coalesced(
            &self.writer_tx,
            &self.write_status,
            logical_session_id,
            event,
        )
        .await
        .map_err(|error| history_write_failed(&error))
    }

    pub async fn finish_updates(&self, logical_session_id: Uuid) -> anyhow::Result<()> {
        writer::send_flush(&self.writer_tx).await?;
        match self.write_status.failure(logical_session_id) {
            Some(message) => Err(Failure::error(FailureKind::HistoryNotSaved, message)),
            None => Ok(()),
        }
    }

    pub async fn subscribe(
        &self,
        logical_session_id: Uuid,
        after_seq: i64,
    ) -> anyhow::Result<EventSubscription> {
        ensure!(after_seq >= 0, "subscription cursor must not be negative");
        let receiver = self
            .write_status
            .broadcast_sender(logical_session_id)
            .subscribe();
        let head = self.head(logical_session_id).await?;
        ensure!(
            after_seq <= head,
            "subscription cursor is ahead of committed history"
        );
        let mut subscription =
            EventSubscription::new(self.clone(), logical_session_id, after_seq, receiver)?;
        subscription.fill_initial(head);
        Ok(subscription)
    }

    pub async fn head(&self, logical_session_id: Uuid) -> anyhow::Result<i64> {
        let mut db = self.db.clone();
        let key = logical_session_id.to_string();
        ensure!(
            session_exists(&mut db, &key).await?,
            "unknown logical session"
        );
        latest_seq(&mut db, &key).await
    }

    pub async fn replay(
        &self,
        logical_session_id: Uuid,
        after_seq: i64,
    ) -> anyhow::Result<Vec<SessionEvent>> {
        ensure!(after_seq >= 0, "replay cursor must not be negative");
        let mut db = self.db.clone();
        let key = logical_session_id.to_string();
        ensure!(
            session_exists(&mut db, &key).await?,
            "unknown logical session"
        );
        let rows = orm::SessionEventRow::filter(
            orm::SessionEventRow::fields()
                .logical_session_id()
                .eq(&key)
                .and(orm::SessionEventRow::fields().seq().gt(after_seq)),
        )
        .order_by(orm::SessionEventRow::fields().seq().asc())
        .limit(256)
        .exec(&mut db)
        .await?;
        let mut events = Vec::with_capacity(rows.len());
        for row in rows {
            let event: Event = serde_json::from_str(&row.payload)
                .map_err(|_| anyhow!("stored session event is invalid"))?;
            events.push(SessionEvent {
                logical_session_id,
                seq: row.seq,
                event,
            });
        }
        Ok(events)
    }
}

fn history_write_failed(error: &anyhow::Error) -> anyhow::Error {
    Failure::error(FailureKind::HistoryNotSaved, format!("{error:#}"))
}
