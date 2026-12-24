use std::collections::BTreeMap;
use std::io::Write as IoWrite;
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
        queued: Instant,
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
    changes: watch::Sender<()>,
) -> mpsc::Sender<Write> {
    let (sender, receiver) = mpsc::channel(CHANNEL_CAPACITY);
    tokio::spawn(async move {
        let _ = run_writer(db, writer_lock, shared, changes, receiver).await;
    });
    sender
}

struct StagedEvents {
    logical_session_id: Uuid,
    events: Vec<Event>,
    bytes: usize,
    deadline: Instant,
    enqueued: Option<Vec<Instant>>,
}

async fn run_writer(
    db: toasty::Db,
    writer_lock: Arc<Mutex<()>>,
    shared: Arc<WriteShared>,
    changes: watch::Sender<()>,
    mut receiver: mpsc::Receiver<Write>,
) -> anyhow::Result<()> {
    let mut db = db;
    let trace = std::env::var_os("ACPC_BATCH_TRACE").map(std::path::PathBuf::from);
    let mut staged: Option<StagedEvents> = None;
    loop {
        let incoming = if let Some(current) = staged.as_ref() {
            match tokio::select! {
                biased;
                write = receiver.recv() => Ok(write),
                _ = tokio::time::sleep_until(current.deadline) => Err(()),
            } {
                Ok(write) => write,
                Err(()) => {
                    let current = staged.take();
                    if let Some(current) = current {
                        let _ = flush_staged(
                            &mut db,
                            &writer_lock,
                            &shared,
                            &changes,
                            current,
                            trace.as_ref(),
                        )
                        .await;
                    }
                    continue;
                }
            }
        } else {
            receiver.recv().await
        };
        let Some(write) = incoming else {
            if let Some(current) = staged.take() {
                let _ = flush_staged(
                    &mut db,
                    &writer_lock,
                    &shared,
                    &changes,
                    current,
                    trace.as_ref(),
                )
                .await;
            }
            return Ok(());
        };
        match write {
            Write::Coalesced { id, event, queued } => {
                if shared.poison_error(id).await.is_some() {
                    continue;
                }
                let bytes = event_size(&event);
                let replace = match staged.as_ref() {
                    Some(current)
                        if current.logical_session_id == id
                            && current.events.len() < event_batch_size()
                            && current.bytes.saturating_add(bytes) <= COALESCED_BATCH_BYTES =>
                    {
                        false
                    }
                    Some(_) => true,
                    None => false,
                };
                if replace && let Some(current) = staged.take() {
                    let _ = flush_staged(
                        &mut db,
                        &writer_lock,
                        &shared,
                        &changes,
                        current,
                        trace.as_ref(),
                    )
                    .await;
                }
                if shared.poison_error(id).await.is_some() {
                    continue;
                }
                let deadline = Instant::now() + COALESCED_BATCH_WINDOW;
                match staged.as_mut() {
                    Some(current) if current.logical_session_id == id => {
                        current.events.push(event);
                        if let Some(enqueued) = current.enqueued.as_mut() {
                            enqueued.push(queued);
                        }
                        current.bytes = current.bytes.saturating_add(bytes);
                        if current.events.len() >= event_batch_size()
                            && let Some(current) = staged.take()
                        {
                            let _ = flush_staged(
                                &mut db,
                                &writer_lock,
                                &shared,
                                &changes,
                                current,
                                trace.as_ref(),
                            )
                            .await;
                        }
                    }
                    _ => {
                        staged = Some(StagedEvents {
                            logical_session_id: id,
                            events: vec![event],
                            bytes,
                            deadline,
                            enqueued: trace.as_ref().map(|_| vec![queued]),
                        });
                        if event_batch_size() == 1
                            && let Some(current) = staged.take()
                        {
                            let _ = flush_staged(
                                &mut db,
                                &writer_lock,
                                &shared,
                                &changes,
                                current,
                                trace.as_ref(),
                            )
                            .await;
                        }
                    }
                }
            }
            Write::Boundary { id, events, reply } => {
                let mut first_error = None;
                if let Some(current) = staged.take() {
                    let staged_session = current.logical_session_id;
                    if let Err(error) = flush_staged(
                        &mut db,
                        &writer_lock,
                        &shared,
                        &changes,
                        current,
                        trace.as_ref(),
                    )
                    .await
                        && staged_session == id
                    {
                        first_error = Some(error);
                    }
                }
                let result = match first_error {
                    Some(error) => Err(error),
                    None => {
                        if let Some(message) = shared.poison_error(id).await {
                            Err(anyhow!(message))
                        } else {
                            commit_events(&mut db, &writer_lock, &shared, &changes, id, events)
                                .await
                        }
                    }
                };
                let _ = reply.send(result);
            }
            Write::Flush { reply } => {
                if let Some(current) = staged.take() {
                    let _ = flush_staged(
                        &mut db,
                        &writer_lock,
                        &shared,
                        &changes,
                        current,
                        trace.as_ref(),
                    )
                    .await;
                }
                let _ = reply.send(());
            }
        }
    }
}

async fn flush_staged(
    db: &mut toasty::Db,
    writer_lock: &Arc<Mutex<()>>,
    shared: &Arc<WriteShared>,
    changes: &watch::Sender<()>,
    staged: StagedEvents,
    trace: Option<&std::path::PathBuf>,
) -> anyhow::Result<Vec<SessionEvent>> {
    let dequeued = Instant::now();
    if let Some(message) = shared.poison_error(staged.logical_session_id).await {
        return Err(anyhow!(message));
    }
    let enqueued = staged.enqueued.clone();
    let logical_session_id = staged.logical_session_id;
    let committed = commit_events(
        db,
        writer_lock,
        shared,
        changes,
        logical_session_id,
        staged.events,
    )
    .await?;
    if let (Some(path), Some(enqueued)) = (trace, enqueued) {
        let waits = enqueued
            .iter()
            .map(|at| dequeued.duration_since(*at).as_micros())
            .collect::<Vec<_>>();
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = writeln!(file, "{waits:?}");
        }
    }
    Ok(committed)
}

async fn commit_events(
    db: &mut toasty::Db,
    writer_lock: &Arc<Mutex<()>>,
    shared: &Arc<WriteShared>,
    _changes: &watch::Sender<()>,
    logical_session_id: Uuid,
    events: Vec<Event>,
) -> anyhow::Result<Vec<SessionEvent>> {
    let _guard = writer_lock.lock().await;
    let result = append_batch_recoverable(db, logical_session_id, events).await;
    drop(_guard);
    match result {
        Ok(committed) => {
            if shared.poison_error(logical_session_id).await.is_none() {
                shared.clear_failure(logical_session_id).await;
            }
            if !committed.is_empty() {
                let batch: Arc<[SessionEvent]> = committed.clone().into();
                let _ = shared.broadcast_sender(logical_session_id).send(batch);
            }
            Ok(committed)
        }
        Err(error) => {
            crate::diagnostics::log_error(
                "local_db",
                "write_failed",
                format!("session event write failed: {error:#}"),
                crate::diagnostics::LogFields::new()
                    .session(logical_session_id.to_string())
                    .details(serde_json::json!({"operation": "append_batch"})),
            );
            shared
                .fail(logical_session_id, &error, !transient_sqlite_error(&error))
                .await;
            Err(error)
        }
    }
}

async fn append_batch_recoverable(
    db: &mut toasty::Db,
    logical_session_id: Uuid,
    events: Vec<Event>,
) -> anyhow::Result<Vec<SessionEvent>> {
    let started = Instant::now();
    let mut attempt = 0u32;
    loop {
        match append_batch_tx(db, logical_session_id, events.clone()).await {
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
            queued: Instant::now(),
        })
        .await
        .map_err(|_| anyhow!("session history writer is closed"))
}
