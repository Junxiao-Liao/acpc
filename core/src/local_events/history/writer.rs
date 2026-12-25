use std::collections::BTreeMap;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use acpc_protocol::events::{Event, SessionEvent};
use anyhow::{anyhow, bail};
use tokio::sync::{Mutex, broadcast, mpsc, oneshot, watch};
use tokio::time::Instant;
use uuid::Uuid;

use crate::db::transient_sqlite_error;
use crate::local_events::database::{EncodedEvent, append_batch_tx, numbered_events};

const CHANNEL_CAPACITY: usize = 64;
const COALESCED_BATCH_WINDOW: Duration = Duration::from_millis(8);
const COALESCED_BATCH_BYTES: usize = 64 * 1024;
const COALESCED_BATCH_EVENTS: usize = 16;
const BROADCAST_CAPACITY: usize = 128;
const TRANSIENT_WRITE_RETRY_BUDGET: Duration = Duration::from_secs(10);

pub(crate) enum Write {
    Coalesced {
        id: Uuid,
        event: Event,
    },
    Boundary {
        id: Uuid,
        events: Vec<Event>,
        reply: oneshot::Sender<anyhow::Result<Arc<[SessionEvent]>>>,
    },
    Flush {
        reply: oneshot::Sender<()>,
    },
}

pub(crate) struct WriteShared {
    poisoned: Mutex<BTreeMap<Uuid, String>>,
    broadcasts: StdMutex<BTreeMap<Uuid, broadcast::Sender<Arc<[SessionEvent]>>>>,
    failures: StdMutex<BTreeMap<Uuid, watch::Sender<Option<String>>>>,
}

impl WriteShared {
    pub(crate) fn new() -> Self {
        Self {
            poisoned: Mutex::new(BTreeMap::new()),
            broadcasts: StdMutex::new(BTreeMap::new()),
            failures: StdMutex::new(BTreeMap::new()),
        }
    }

    pub(crate) fn broadcast_sender(
        &self,
        logical_session_id: Uuid,
    ) -> broadcast::Sender<Arc<[SessionEvent]>> {
        let mut broadcasts = self
            .broadcasts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        broadcasts
            .entry(logical_session_id)
            .or_insert_with(|| broadcast::channel(BROADCAST_CAPACITY).0)
            .clone()
    }

    pub(crate) async fn poison_error(&self, logical_session_id: Uuid) -> Option<String> {
        self.poisoned.lock().await.get(&logical_session_id).cloned()
    }

    pub(crate) fn failure_watch(
        &self,
        logical_session_id: Uuid,
    ) -> watch::Receiver<Option<String>> {
        let mut failures = self
            .failures
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        failures
            .entry(logical_session_id)
            .or_insert_with(|| watch::channel(None).0)
            .subscribe()
    }

    async fn fail(&self, logical_session_id: Uuid, error: &anyhow::Error, fatal: bool) {
        let message = error.to_string();
        if fatal {
            self.poisoned
                .lock()
                .await
                .entry(logical_session_id)
                .or_insert_with(|| message.clone());
        }
        let sender = {
            let mut failures = self
                .failures
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            failures
                .entry(logical_session_id)
                .or_insert_with(|| watch::channel(None).0)
                .clone()
        };
        sender.send_replace(Some(message));
    }

    async fn clear_failure(&self, logical_session_id: Uuid) {
        let sender = {
            let failures = self
                .failures
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            failures.get(&logical_session_id).cloned()
        };
        if let Some(sender) = sender
            && sender.borrow().is_some()
        {
            sender.send_replace(None);
        }
    }
}

pub(crate) fn spawn_writer(
    db: toasty::Db,
    writer_lock: Arc<Mutex<()>>,
    shared: Arc<WriteShared>,
) -> mpsc::Sender<Write> {
    let (sender, receiver) = mpsc::channel(CHANNEL_CAPACITY);
    let writer = Writer {
        db,
        writer_lock,
        shared,
        staged: BTreeMap::new(),
    };
    tokio::spawn(writer.run(receiver));
    sender
}

struct StagedEvents {
    events: Vec<EncodedEvent>,
    bytes: usize,
    deadline: Instant,
}

struct Writer {
    db: toasty::Db,
    writer_lock: Arc<Mutex<()>>,
    shared: Arc<WriteShared>,
    staged: BTreeMap<Uuid, StagedEvents>,
}

enum NextWrite {
    Write(Option<Write>),
    Deadline,
}

async fn recv_next_write(
    receiver: &mut mpsc::Receiver<Write>,
    deadline: Option<Instant>,
) -> NextWrite {
    if let Some(deadline) = deadline {
        return tokio::select! {
            biased;
            write = receiver.recv() => NextWrite::Write(write),
            _ = tokio::time::sleep_until(deadline) => NextWrite::Deadline,
        };
    }
    NextWrite::Write(receiver.recv().await)
}

impl Writer {
    async fn run(mut self, mut receiver: mpsc::Receiver<Write>) {
        loop {
            let deadline = self.staged.values().map(|staged| staged.deadline).min();
            match recv_next_write(&mut receiver, deadline).await {
                NextWrite::Deadline => {}
                NextWrite::Write(None) => {
                    self.flush_all().await;
                    return;
                }
                NextWrite::Write(Some(Write::Coalesced { id, event })) => {
                    self.stage(id, event).await;
                }
                NextWrite::Write(Some(Write::Boundary { id, events, reply })) => {
                    let _ = reply.send(self.write_boundary(id, events).await);
                }
                NextWrite::Write(Some(Write::Flush { reply })) => {
                    self.flush_all().await;
                    let _ = reply.send(());
                }
            }
            self.flush_due(Instant::now()).await;
        }
    }

    async fn stage(&mut self, logical_session_id: Uuid, event: Event) {
        let event = match EncodedEvent::new(event) {
            Ok(event) => event,
            Err(error) => {
                self.shared.fail(logical_session_id, &error, true).await;
                return;
            }
        };
        let bytes = event.payload.len();
        if self
            .staged
            .get(&logical_session_id)
            .is_some_and(|staged| staged.bytes.saturating_add(bytes) > COALESCED_BATCH_BYTES)
        {
            let _ = self.flush(logical_session_id).await;
        }
        let staged = self
            .staged
            .entry(logical_session_id)
            .or_insert_with(|| StagedEvents {
                events: Vec::new(),
                bytes: 0,
                deadline: Instant::now() + COALESCED_BATCH_WINDOW,
            });
        staged.bytes = staged.bytes.saturating_add(bytes);
        staged.events.push(event);
        if staged.events.len() >= COALESCED_BATCH_EVENTS {
            let _ = self.flush(logical_session_id).await;
        }
    }

    async fn write_boundary(
        &mut self,
        logical_session_id: Uuid,
        events: Vec<Event>,
    ) -> anyhow::Result<Arc<[SessionEvent]>> {
        self.flush(logical_session_id).await?;
        let events = events
            .into_iter()
            .map(EncodedEvent::new)
            .collect::<anyhow::Result<Vec<_>>>()?;
        let first_seq = self.commit(logical_session_id, &events).await?;
        Ok(self.publish(logical_session_id, first_seq, events))
    }

    async fn flush_due(&mut self, now: Instant) {
        let due: Vec<Uuid> = self
            .staged
            .iter()
            .filter(|(_, staged)| staged.deadline <= now)
            .map(|(id, _)| *id)
            .collect();
        for logical_session_id in due {
            let _ = self.flush(logical_session_id).await;
        }
    }

    async fn flush_all(&mut self) {
        for logical_session_id in self.staged.keys().copied().collect::<Vec<_>>() {
            let _ = self.flush(logical_session_id).await;
        }
    }

    async fn flush(&mut self, logical_session_id: Uuid) -> anyhow::Result<()> {
        let Some(staged) = self.staged.remove(&logical_session_id) else {
            return Ok(());
        };
        match self.commit(logical_session_id, &staged.events).await {
            Ok(first_seq) => {
                self.publish(logical_session_id, first_seq, staged.events);
                Ok(())
            }
            Err(error) => {
                if transient_sqlite_error(&error) {
                    let kept = StagedEvents {
                        deadline: Instant::now() + COALESCED_BATCH_WINDOW,
                        ..staged
                    };
                    self.staged.insert(logical_session_id, kept);
                }
                Err(error)
            }
        }
    }

    async fn commit(
        &mut self,
        logical_session_id: Uuid,
        events: &[EncodedEvent],
    ) -> anyhow::Result<i64> {
        if let Some(message) = self.shared.poison_error(logical_session_id).await {
            bail!(message);
        }
        let writer_lock = Arc::clone(&self.writer_lock);
        let guard = writer_lock.lock().await;
        let result = self
            .append_batch_recoverable(logical_session_id, events)
            .await;
        drop(guard);
        match &result {
            Ok(_) => self.shared.clear_failure(logical_session_id).await,
            Err(error) => {
                crate::diagnostics::log_error(
                    "local_db",
                    "write_failed",
                    format!("session event write failed: {error:#}"),
                    &crate::diagnostics::LogFields::new()
                        .session(logical_session_id.to_string())
                        .details(serde_json::json!({"operation": "append_batch"})),
                );
                self.shared
                    .fail(logical_session_id, error, !transient_sqlite_error(error))
                    .await;
            }
        }
        result
    }

    fn publish(
        &self,
        logical_session_id: Uuid,
        first_seq: i64,
        events: Vec<EncodedEvent>,
    ) -> Arc<[SessionEvent]> {
        let committed = numbered_events(logical_session_id, first_seq, events);
        if !committed.is_empty() {
            let _ = self
                .shared
                .broadcast_sender(logical_session_id)
                .send(Arc::clone(&committed));
        }
        committed
    }

    async fn append_batch_recoverable(
        &mut self,
        logical_session_id: Uuid,
        events: &[EncodedEvent],
    ) -> anyhow::Result<i64> {
        let started = Instant::now();
        let mut attempt = 0u32;
        loop {
            match append_batch_tx(&mut self.db, logical_session_id, events).await {
                Err(error) if transient_sqlite_error(&error) => {
                    let elapsed = started.elapsed();
                    if elapsed >= TRANSIENT_WRITE_RETRY_BUDGET {
                        return Err(error);
                    }
                    attempt += 1;
                    let remaining = TRANSIENT_WRITE_RETRY_BUDGET - elapsed;
                    tokio::time::sleep(crate::db::retry_delay(attempt).min(remaining)).await;
                }
                result => return result,
            }
        }
    }
}

pub(crate) async fn send_boundary(
    sender: &mpsc::Sender<Write>,
    logical_session_id: Uuid,
    events: Vec<Event>,
) -> anyhow::Result<Arc<[SessionEvent]>> {
    let (reply, outcome) = oneshot::channel();
    sender
        .send(Write::Boundary {
            id: logical_session_id,
            events,
            reply,
        })
        .await
        .map_err(|_| anyhow!("session history writer is closed"))?;
    outcome
        .await
        .map_err(|_| anyhow!("session history writer stopped before replying"))?
}

pub(crate) async fn send_flush(sender: &mpsc::Sender<Write>) -> anyhow::Result<()> {
    let (reply, outcome) = oneshot::channel();
    sender
        .send(Write::Flush { reply })
        .await
        .map_err(|_| anyhow!("session history writer is closed"))?;
    outcome
        .await
        .map_err(|_| anyhow!("session history writer stopped before replying"))
}

pub(crate) async fn send_coalesced(
    sender: &mpsc::Sender<Write>,
    shared: &WriteShared,
    logical_session_id: Uuid,
    event: Event,
) -> anyhow::Result<()> {
    if let Some(message) = shared.poison_error(logical_session_id).await {
        bail!(message);
    }
    sender
        .send(Write::Coalesced {
            id: logical_session_id,
            event,
        })
        .await
        .map_err(|_| anyhow!("session history writer is closed"))
}
