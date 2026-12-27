use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex as StdMutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(target_os = "linux")]
use acpc_core::{LiveSession, LocalEventStore};
use acpc_protocol::capabilities::SessionControls;
use acpc_protocol::events::{Event, SessionEvent};
use acpc_protocol::remote_work::{BridgeServerMessage, RemoteWorkSummary};
use axum::http::StatusCode;
use serde_json::Value;
use tokio::sync::{Mutex, mpsc, oneshot, watch};
use uuid::Uuid;

use super::history::BridgeHistory;
use super::stored_event::StoredEvent;
use super::strings::REMOTE_WORK_CLOSED;
#[cfg(target_os = "linux")]
use super::strings::WORK_REPLAY_FAILED;
use crate::local_routes::live_changes::LiveChanges;
use crate::{ApiError, DetailedError};

mod connections;
#[cfg(target_os = "linux")]
mod lifecycle;
mod progress;
mod room;
mod works;

const LONGEST_FOLDER: usize = 4096;
const LONGEST_NAME: usize = 1000;
#[cfg(target_os = "linux")]
pub(super) const HOSTED_DEATH_POLL_INTERVAL: std::time::Duration =
    std::time::Duration::from_secs(1);

type PendingReply = oneshot::Sender<Result<Value, DetailedError>>;

#[derive(Clone, Default)]
pub(crate) struct RemoteWorks {
    pub(super) inner: Arc<Inner>,
}

pub(super) struct Inner {
    pub(super) works: Mutex<BTreeMap<Uuid, WorkEntry>>,
    live: LiveChanges,
}

impl Default for Inner {
    fn default() -> Self {
        Self {
            works: Mutex::new(BTreeMap::new()),
            live: LiveChanges::default(),
        }
    }
}

pub(super) struct WorkEntry {
    pub(super) owner: String,
    pub(super) summary: RemoteWorkSummary,
    pub(super) unnamed: bool,
    pub(super) changes: watch::Sender<()>,
    pub(super) closed: watch::Sender<bool>,
    pub(super) backend: WorkBackend,
}

pub(super) enum WorkBackend {
    Bridged(Bridged),
    #[cfg(target_os = "linux")]
    Hosted {
        session: LiveSession,
        store: LocalEventStore,
    },
}

pub(super) struct Bridged {
    pub(super) state: Arc<BridgedState>,
    pub(super) history: BridgeHistory,
    pub(super) controls_bytes: usize,
}

pub(crate) struct BridgedState {
    pub(super) outbound: mpsc::Sender<BridgeServerMessage>,
    pending: StdMutex<HashMap<Uuid, PendingReply>>,
}

impl BridgedState {
    fn new(outbound: mpsc::Sender<BridgeServerMessage>) -> Self {
        Self {
            outbound,
            pending: StdMutex::default(),
        }
    }

    fn pending(&self) -> MutexGuard<'_, HashMap<Uuid, PendingReply>> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn expect_reply(
        &self,
        request_id: Uuid,
    ) -> oneshot::Receiver<Result<Value, DetailedError>> {
        let (reply, answer) = oneshot::channel();
        let mut pending = self.pending();
        pending.retain(|_, reply| !reply.is_closed());
        pending.insert(request_id, reply);
        answer
    }

    pub(super) fn take_pending(&self, request_id: Uuid) -> Option<PendingReply> {
        self.pending().remove(&request_id)
    }

    fn reject_pending(&self, status: StatusCode, error: &'static str) {
        let rejected = std::mem::take(&mut *self.pending());
        for reply in rejected.into_values() {
            let _ = reply.send(Err(ApiError(status, error).into()));
        }
    }

    fn close(&self, status: StatusCode, error: &'static str) {
        let _ = self.outbound.try_send(BridgeServerMessage::Close);
        self.reject_pending(status, error);
    }
}

pub(super) fn summary_control_update(update: &Value) -> bool {
    matches!(
        update.get("sessionUpdate").and_then(Value::as_str),
        Some(
            "available_commands_update"
                | "current_model_update"
                | "current_mode_update"
                | "config_option_update"
        )
    )
}

fn apply_summary_control_event(
    summary: &mut RemoteWorkSummary,
    id: Uuid,
    event: &SessionEvent,
) -> bool {
    let root_id = id.to_string();
    match &event.event {
        Event::HarnessBound {
            harness_id,
            model_id,
            ..
        } => {
            if summary.harness != *harness_id {
                summary.controls.commands.clear();
            }
            summary.harness.clone_from(harness_id);
            if let Some(model) = model_id {
                summary.controls.current_model = Some(model.clone());
            }
            true
        }
        Event::AgentUpdate { update } => {
            summary.controls.apply_session_update(update);
            summary_control_update(update)
        }
        Event::OrchestrationUpdate { session_id, update } if session_id == &root_id => {
            summary.controls.apply_session_update(update);
            summary_control_update(update)
        }
        _ => false,
    }
}

impl WorkEntry {
    async fn stop(self) {
        self.closed.send_replace(true);
        self.backend.stop().await;
    }

    async fn stop_with_host(self) {
        match self.backend.bridged() {
            Some(bridged) => {
                self.closed.send_replace(true);
                bridged
                    .state
                    .reject_pending(StatusCode::GONE, REMOTE_WORK_CLOSED);
            }
            None => self.stop().await,
        }
    }
}

#[cfg(target_os = "linux")]
impl WorkBackend {
    pub(super) fn bridged(&self) -> Option<&Bridged> {
        match self {
            Self::Bridged(bridged) => Some(bridged),
            Self::Hosted { .. } => None,
        }
    }

    pub(super) fn bridged_mut(&mut self) -> Option<&mut Bridged> {
        match self {
            Self::Bridged(bridged) => Some(bridged),
            Self::Hosted { .. } => None,
        }
    }
}

#[cfg(not(target_os = "linux"))]
impl WorkBackend {
    pub(super) fn bridged(&self) -> Option<&Bridged> {
        let Self::Bridged(bridged) = self;
        Some(bridged)
    }

    pub(super) fn bridged_mut(&mut self) -> Option<&mut Bridged> {
        let Self::Bridged(bridged) = self;
        Some(bridged)
    }
}

#[cfg(target_os = "linux")]
impl WorkBackend {
    async fn stop(self) {
        match self {
            WorkBackend::Bridged(bridged) => {
                bridged.state.close(StatusCode::GONE, REMOTE_WORK_CLOSED);
            }
            WorkBackend::Hosted { session, .. } => {
                session.stop().await;
            }
        }
    }
}

#[cfg(not(target_os = "linux"))]
impl WorkBackend {
    async fn stop(self) {
        let WorkBackend::Bridged(bridged) = self;
        bridged.state.close(StatusCode::GONE, REMOTE_WORK_CLOSED);
    }
}

pub(crate) struct BridgedRegistration {
    pub owner: String,
    pub id: Uuid,
    pub title: String,
    pub harness: String,
    pub computer: Option<String>,
    pub cwd: String,
    pub controls: SessionControls,
    pub controls_bytes: usize,
    pub capabilities: Vec<String>,
    pub outbound: mpsc::Sender<BridgeServerMessage>,
}

impl RemoteWorks {
    pub(crate) async fn stop_all(&self) {
        let works = std::mem::take(&mut *self.inner.works.lock().await);
        futures_util::future::join_all(
            works
                .into_values()
                .map(|entry| async move { entry.stop_with_host().await }),
        )
        .await;
    }

    pub(crate) fn subscribe_live(&self, owner: &str) -> watch::Receiver<()> {
        self.inner.live.watch(owner)
    }

    pub(super) fn notify_live(&self, owner: &str) {
        self.inner.live.notify(owner);
    }
}

pub(super) enum Replay {
    Bridged(Vec<StoredEvent>),
    #[cfg(target_os = "linux")]
    Hosted(LocalEventStore),
}

impl Replay {
    #[cfg(target_os = "linux")]
    pub(super) fn of(entry: &WorkEntry, after_seq: i64) -> Self {
        match &entry.backend {
            WorkBackend::Bridged(bridged) => Self::Bridged(bridged.history.replay(after_seq)),
            WorkBackend::Hosted { store, .. } => Self::Hosted(store.clone()),
        }
    }

    #[cfg(not(target_os = "linux"))]
    pub(super) fn of(entry: &WorkEntry, after_seq: i64) -> Self {
        let WorkBackend::Bridged(bridged) = &entry.backend;
        Self::Bridged(bridged.history.replay(after_seq))
    }

    #[cfg(target_os = "linux")]
    pub(super) async fn events(
        self,
        id: Uuid,
        after_seq: i64,
    ) -> Result<Vec<StoredEvent>, ApiError> {
        let failed = || ApiError(StatusCode::INTERNAL_SERVER_ERROR, WORK_REPLAY_FAILED);
        match self {
            Self::Bridged(events) => Ok(events),
            Self::Hosted(store) => store
                .replay(id, after_seq)
                .await
                .map_err(|_| failed())?
                .iter()
                .map(|event| StoredEvent::encode(event).map_err(|_| failed()))
                .collect(),
        }
    }

    #[cfg(not(target_os = "linux"))]
    pub(super) async fn events(self, _: Uuid, _: i64) -> Result<Vec<StoredEvent>, ApiError> {
        let Self::Bridged(events) = self;
        Ok(events)
    }
}

pub(super) fn folder_name(input: &str) -> String {
    readable_name(input, ".", LONGEST_FOLDER)
}

pub(super) fn short_name(input: &str, fallback: &str) -> String {
    readable_name(input, fallback, LONGEST_NAME)
}

fn readable_name(input: &str, fallback: &str, longest: usize) -> String {
    let clean: String = input.chars().filter(|ch| !ch.is_control()).collect();
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        return fallback.to_owned();
    }
    match trimmed.char_indices().nth(longest) {
        Some((end, _)) => format!("{}…", trimmed.get(..end).unwrap_or_default().trim_end()),
        None => trimmed.to_owned(),
    }
}

pub(super) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis() as i64)
}
