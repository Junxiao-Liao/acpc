use std::sync::Arc;
use std::time::Duration;

use acpc_protocol::events::Event;
use anyhow::anyhow;
use tokio::sync::{Mutex, mpsc, oneshot};
use tokio::time::Instant;
use uuid::Uuid;

use super::turn_timing::TurnTiming;
use super::write_queue::{Batch, WriteQueue, Written};
use super::write_status::WriteStatus;
use crate::db::{retry_delay, storage_error, storage_error_cause};
use crate::local_events::database::{EncodedEvent, append_batch_tx, numbered_events, write_alone};

const CHANNEL_CAPACITY: usize = 64;
const QUIET_TIME: Duration = Duration::from_secs(1);
const TIME_BETWEEN_ATTEMPTS: Duration = Duration::from_secs(1);
const WAITING_BYTES: usize = 64 * 1024 * 1024;
pub(crate) const WAIT_AT_THE_END: Duration = Duration::from_secs(10);

pub(crate) enum Write {
    Coalesced {
        id: Uuid,
        event: Event,
    },
    Boundary {
        id: Uuid,
        events: Vec<Event>,
        reply: oneshot::Sender<Written>,
    },
    Flush {
        reply: oneshot::Sender<()>,
    },
    GiveUp {
        id: Option<Uuid>,
        reply: oneshot::Sender<Vec<UnsavedHistory>>,
    },
}

#[derive(Debug, Clone)]
pub struct UnsavedHistory {
    pub logical_session_id: Uuid,
    pub error: String,
}

pub(crate) fn spawn_writer(
    db: toasty::Db,
    writer_lock: Arc<Mutex<()>>,
    status: Arc<WriteStatus>,
) -> mpsc::Sender<Write> {
    let (sender, receiver) = mpsc::channel(CHANNEL_CAPACITY);
    let writer = Writer {
        db,
        writer_lock,
        status,
        queue: WriteQueue::default(),
        stall: None,
        flushes: Vec::new(),
        turn_timing: TurnTiming::default(),
    };
    tokio::spawn(writer.run(receiver));
    sender
}

struct Stall {
    since: Instant,
    attempts: u32,
    next_attempt: Instant,
    error: String,
    reported: bool,
    given_up: bool,
}

struct Writer {
    db: toasty::Db,
    writer_lock: Arc<Mutex<()>>,
    status: Arc<WriteStatus>,
    queue: WriteQueue,
    stall: Option<Stall>,
    flushes: Vec<oneshot::Sender<()>>,
    turn_timing: TurnTiming,
}

enum NextWrite {
    Write(Option<Write>),
    Due,
}

async fn recv_next_write(receiver: &mut mpsc::Receiver<Write>, due: Option<Instant>) -> NextWrite {
    if let Some(due) = due {
        return tokio::select! {
            biased;
            write = receiver.recv() => NextWrite::Write(write),
            _ = tokio::time::sleep_until(due) => NextWrite::Due,
        };
    }
    NextWrite::Write(receiver.recv().await)
}

impl Writer {
    async fn run(mut self, mut receiver: mpsc::Receiver<Write>) {
        loop {
            match recv_next_write(&mut receiver, self.next_attempt()).await {
                NextWrite::Due => {}
                NextWrite::Write(None) => {
                    self.write_the_rest().await;
                    return;
                }
                NextWrite::Write(Some(write)) => self.accept(write),
            }
            self.write_due().await;
        }
    }

    fn next_attempt(&self) -> Option<Instant> {
        let due = self.queue.next_due()?;
        Some(match &self.stall {
            Some(stall) => stall.next_attempt,
            None => due,
        })
    }

    fn accept(&mut self, write: Write) {
        match write {
            Write::Coalesced { id, event } => self.accept_update(id, event),
            Write::Boundary { id, events, reply } => {
                let encoded = match self.status.failure(id) {
                    Some(message) => Err(anyhow!(message)),
                    None => events.into_iter().map(EncodedEvent::new).collect(),
                };
                match encoded {
                    Ok(events) => self.queue.add_boundary(id, events, reply),
                    Err(error) => {
                        let _ = reply.send(Err(error));
                    }
                }
            }
            Write::Flush { reply } => self.flushes.push(reply),
            Write::GiveUp { id, reply } => {
                let _ = reply.send(self.give_up(id));
            }
        }
    }

    fn accept_update(&mut self, logical_session_id: Uuid, event: Event) {
        if self.status.failure(logical_session_id).is_some() {
            return;
        }
        self.queue.add_update(logical_session_id, event);
        if self.queue.bytes() > WAITING_BYTES
            && let Some(stall) = &self.stall
        {
            let error = stall.error.clone();
            self.end_session(logical_session_id, &error);
        }
    }

    fn give_up(&mut self, id: Option<Uuid>) -> Vec<UnsavedHistory> {
        let Some(stall) = &mut self.stall else {
            return Vec::new();
        };
        stall.given_up = true;
        let error = stall.error.clone();
        let sessions = id.map_or_else(|| self.queue.sessions(), |id| vec![id]);
        for logical_session_id in &sessions {
            self.end_session(*logical_session_id, &error);
        }
        sessions
            .into_iter()
            .map(|logical_session_id| UnsavedHistory {
                logical_session_id,
                error: error.clone(),
            })
            .collect()
    }

    fn end_session(&mut self, logical_session_id: Uuid, message: &str) {
        self.status.fail(logical_session_id, message);
        for batch in self.queue.remove_session(logical_session_id) {
            batch.answer(Err(anyhow!(message.to_owned())));
        }
    }

    async fn write_due(&mut self) {
        if self
            .stall
            .as_ref()
            .is_some_and(|stall| stall.next_attempt > Instant::now())
            && !self.queue.is_empty()
        {
            return;
        }
        while let Some((logical_session_id, batch)) =
            self.queue.take_first(!self.flushes.is_empty())
        {
            if !batch.abandoned() && !self.write(logical_session_id, batch).await {
                return;
            }
        }
        if self.queue.is_empty() {
            if self.stall.as_ref().is_none_or(|stall| !stall.given_up) {
                self.storage_works();
            }
            for flush in self.flushes.drain(..) {
                let _ = flush.send(());
            }
        }
    }

    async fn write_the_rest(&mut self) {
        let end = Instant::now() + WAIT_AT_THE_END;
        while let Some(attempt) = self.next_attempt().filter(|attempt| *attempt < end) {
            tokio::time::sleep_until(attempt).await;
            self.write_due().await;
        }
    }

    async fn write(&mut self, logical_session_id: Uuid, mut batch: Batch) -> bool {
        let started = Instant::now();
        if let Err(error) = batch.encode() {
            self.end_session(logical_session_id, &error.to_string());
            batch.answer(Err(error));
            return true;
        }
        let appending = append_batch_tx(&mut self.db, logical_session_id, &batch.events);
        let written = write_alone(&self.writer_lock, appending).await;
        match written {
            Ok(first_seq) => {
                self.storage_works();
                self.publish(logical_session_id, first_seq, batch);
                true
            }
            Err(error) if storage_error(&error) => {
                self.queue.put_back(logical_session_id, batch);
                self.storage_failed(logical_session_id, &error, started);
                false
            }
            Err(error) => {
                log_failed_write(logical_session_id, &error);
                self.end_session(logical_session_id, &error.to_string());
                batch.answer(Err(error));
                true
            }
        }
    }

    fn storage_works(&mut self) {
        self.stall = None;
        self.status.clear_storage_problem();
    }

    fn storage_failed(&mut self, logical_session_id: Uuid, error: &anyhow::Error, at: Instant) {
        let now = Instant::now();
        let (since, attempts, reported) = self.stall.as_ref().map_or((at, 1, false), |stall| {
            (
                stall.since,
                stall.attempts.saturating_add(1),
                stall.reported,
            )
        });
        let lasts = now.duration_since(since) >= QUIET_TIME;
        let cause = storage_error_cause(error);
        if lasts {
            self.status.report_storage_problem(cause.clone());
            if !reported {
                log_failed_write(logical_session_id, error);
            }
        }
        let pause = if lasts {
            TIME_BETWEEN_ATTEMPTS
        } else {
            retry_delay(attempts)
        };
        self.stall = Some(Stall {
            since,
            attempts,
            next_attempt: now + pause,
            error: cause,
            reported: lasts,
            given_up: false,
        });
    }

    fn publish(&mut self, logical_session_id: Uuid, first_seq: i64, mut batch: Batch) {
        let events = std::mem::take(&mut batch.events);
        let committed = numbered_events(logical_session_id, first_seq, events);
        self.turn_timing.follow(&committed);
        if !committed.is_empty() {
            let _ = self
                .status
                .broadcast_sender(logical_session_id)
                .send(Arc::clone(&committed));
        }
        batch.answer(Ok(committed));
    }
}

fn log_failed_write(logical_session_id: Uuid, error: &anyhow::Error) {
    crate::diagnostics::log_error(
        "local_db",
        "write_failed",
        format!("session event write failed: {error:#}"),
        &crate::diagnostics::LogFields::new()
            .session(logical_session_id.to_string())
            .details(serde_json::json!({"operation": "append_batch"})),
    );
}

fn closed() -> anyhow::Error {
    anyhow!("session history writer is closed")
}

pub(crate) async fn start_boundary(
    sender: &mpsc::Sender<Write>,
    logical_session_id: Uuid,
    events: Vec<Event>,
) -> anyhow::Result<impl Future<Output = Written> + Send + use<>> {
    let (reply, written) = oneshot::channel();
    sender
        .send(Write::Boundary {
            id: logical_session_id,
            events,
            reply,
        })
        .await
        .map_err(|_| closed())?;
    Ok(async { written.await.map_err(|_| closed())? })
}

pub(crate) async fn send_flush(sender: &mpsc::Sender<Write>) -> anyhow::Result<()> {
    let (reply, flushed) = oneshot::channel();
    sender
        .send(Write::Flush { reply })
        .await
        .map_err(|_| closed())?;
    flushed.await.map_err(|_| closed())
}

pub(crate) async fn send_give_up(
    sender: &mpsc::Sender<Write>,
    id: Option<Uuid>,
) -> Vec<UnsavedHistory> {
    let (reply, unsaved) = oneshot::channel();
    match sender.send(Write::GiveUp { id, reply }).await {
        Ok(()) => unsaved.await.unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

pub(crate) async fn send_coalesced(
    sender: &mpsc::Sender<Write>,
    status: &WriteStatus,
    logical_session_id: Uuid,
    event: Event,
) -> anyhow::Result<()> {
    if let Some(message) = status.failure(logical_session_id) {
        return Err(anyhow!(message));
    }
    sender
        .send(Write::Coalesced {
            id: logical_session_id,
            event,
        })
        .await
        .map_err(|_| closed())
}
