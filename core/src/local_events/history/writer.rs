use std::collections::BTreeMap;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use acpc_protocol::events::{Event, SessionEvent};
use anyhow::{anyhow, bail};
use tokio::sync::{Mutex, broadcast, mpsc, oneshot, watch};
use tokio::time::Instant;
use uuid::Uuid;

use crate::db::transient_sqlite_error;
use crate::local_events::database::append_batch_tx;

const CHANNEL_CAPACITY: usize = 64;
const COALESCED_BATCH_WINDOW: Duration = Duration::from_millis(8);
const COALESCED_BATCH_BYTES: usize = 64 * 1024;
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
        reply: oneshot::Sender<anyhow::Result<Vec<SessionEvent>>>,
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

pub(crate) fn event_batch_size() -> usize {
    std::env::var("ACPC_EVENT_BATCH_SIZE")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(16)
        .clamp(1, 32)
}

pub(crate) fn spawn_writer(
    db: toasty::Db,
    writer_lock: Arc<Mutex<()>>,
    shared: Arc<WriteShared>,
    _changes: watch::Sender<()>,
) -> mpsc::Sender<Write> {
    let (sender, receiver) = mpsc::channel(CHANNEL_CAPACITY);
    tokio::spawn(async move {
        let _ = run_writer(db, writer_lock, shared, receiver).await;
    });
    sender
}

struct StagedEvents {
    logical_session_id: Uuid,
    events: Vec<Event>,
    bytes: usize,
    deadline: Instant,
}

struct WriterContext {
    db: toasty::Db,
    writer_lock: Arc<Mutex<()>>,
    shared: Arc<WriteShared>,
}

enum NextWrite {
    Write(Option<Write>),
    Deadline,
}

async fn run_writer(
    db: toasty::Db,
    writer_lock: Arc<Mutex<()>>,
    shared: Arc<WriteShared>,
    mut receiver: mpsc::Receiver<Write>,
) -> anyhow::Result<()> {
    let mut context = WriterContext {
        db,
        writer_lock,
        shared,
    };
    let mut staged: Option<StagedEvents> = None;
    loop {
        let deadline = staged.as_ref().map(|current| current.deadline);
        match recv_next_write(&mut receiver, deadline).await {
            NextWrite::Deadline => context.flush_on_deadline(&mut staged).await,
            NextWrite::Write(None) => {
                context.flush_staged_slot(&mut staged).await;
                return Ok(());
            }
            NextWrite::Write(Some(Write::Coalesced { id, event })) => {
                context.stage_coalesced(&mut staged, id, event).await;
            }
            NextWrite::Write(Some(Write::Boundary { id, events, reply })) => {
                context
                    .handle_boundary(&mut staged, id, events, reply)
                    .await;
            }
            NextWrite::Write(Some(Write::Flush { reply })) => {
                context.flush_staged_slot(&mut staged).await;
                let _ = reply.send(());
            }
        }
    }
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

impl WriterContext {
    async fn flush_on_deadline(&mut self, staged: &mut Option<StagedEvents>) {
        self.flush_staged_slot(staged).await;
    }

    async fn flush_staged_slot(&mut self, staged: &mut Option<StagedEvents>) {
        if let Some(current) = staged.take() {
            let _ = self.flush_staged(current).await;
        }
    }

    async fn stage_coalesced(
        &mut self,
        staged: &mut Option<StagedEvents>,
        logical_session_id: Uuid,
        event: Event,
    ) {
        if self.shared.poison_error(logical_session_id).await.is_some() {
            return;
        }
        let bytes = event_size(&event);
        if should_replace_staged(staged.as_ref(), logical_session_id, bytes) {
            self.flush_staged_slot(staged).await;
        }
        if self.shared.poison_error(logical_session_id).await.is_some() {
            return;
        }
        let full = stage_event(staged, logical_session_id, event, bytes);
        if full {
            self.flush_staged_slot(staged).await;
        }
    }

    async fn handle_boundary(
        &mut self,
        staged: &mut Option<StagedEvents>,
        logical_session_id: Uuid,
        events: Vec<Event>,
        reply: oneshot::Sender<anyhow::Result<Vec<SessionEvent>>>,
    ) {
        let mut first_error = None;
        if let Some(current) = staged.take() {
            let staged_session = current.logical_session_id;
            if let Err(error) = self.flush_staged(current).await
                && staged_session == logical_session_id
            {
                first_error = Some(error);
            }
        }
        let result = match first_error {
            Some(error) => Err(error),
            None => {
                if let Some(message) = self.shared.poison_error(logical_session_id).await {
                    Err(anyhow!(message))
                } else {
                    self.commit_events(logical_session_id, events).await
                }
            }
        };
        let _ = reply.send(result);
    }

    async fn flush_staged(&mut self, staged: StagedEvents) -> anyhow::Result<Vec<SessionEvent>> {
        if let Some(message) = self.shared.poison_error(staged.logical_session_id).await {
            return Err(anyhow!(message));
        }
        self.commit_events(staged.logical_session_id, staged.events)
            .await
    }

    async fn commit_events(
        &mut self,
        logical_session_id: Uuid,
        events: Vec<Event>,
    ) -> anyhow::Result<Vec<SessionEvent>> {
        let writer_lock = Arc::clone(&self.writer_lock);
        let guard = writer_lock.lock().await;
        let result = self
            .append_batch_recoverable(logical_session_id, events)
            .await;
        drop(guard);
        match result {
            Ok(committed) => {
                if self.shared.poison_error(logical_session_id).await.is_none() {
                    self.shared.clear_failure(logical_session_id).await;
                }
                if !committed.is_empty() {
                    let batch: Arc<[SessionEvent]> = committed.clone().into();
                    let _ = self.shared.broadcast_sender(logical_session_id).send(batch);
                }
                Ok(committed)
            }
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
                    .fail(logical_session_id, &error, !transient_sqlite_error(&error))
                    .await;
                Err(error)
            }
        }
    }

    async fn append_batch_recoverable(
        &mut self,
        logical_session_id: Uuid,
        events: Vec<Event>,
    ) -> anyhow::Result<Vec<SessionEvent>> {
        let started = Instant::now();
        let mut attempt = 0u32;
        loop {
            match append_batch_tx(&mut self.db, logical_session_id, events.clone()).await {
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

fn should_replace_staged(
    staged: Option<&StagedEvents>,
    logical_session_id: Uuid,
    bytes: usize,
) -> bool {
    match staged {
        Some(current)
            if current.logical_session_id == logical_session_id
                && current.events.len() < event_batch_size()
                && current.bytes.saturating_add(bytes) <= COALESCED_BATCH_BYTES =>
        {
            false
        }
        Some(_) => true,
        None => false,
    }
}

fn stage_event(
    staged: &mut Option<StagedEvents>,
    logical_session_id: Uuid,
    event: Event,
    bytes: usize,
) -> bool {
    let deadline = Instant::now() + COALESCED_BATCH_WINDOW;
    match staged.as_mut() {
        Some(current) if current.logical_session_id == logical_session_id => {
            current.events.push(event);
            current.bytes = current.bytes.saturating_add(bytes);
        }
        _ => {
            *staged = Some(StagedEvents {
                logical_session_id,
                events: vec![event],
                bytes,
                deadline,
            });
        }
    }
    staged
        .as_ref()
        .is_some_and(|current| current.events.len() >= event_batch_size())
}

fn event_size(event: &Event) -> usize {
    serde_json::to_vec(event).map_or(usize::MAX, |bytes| bytes.len())
}

pub(crate) async fn send_boundary(
    sender: &mpsc::Sender<Write>,
    logical_session_id: Uuid,
    events: Vec<Event>,
) -> anyhow::Result<Vec<SessionEvent>> {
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
