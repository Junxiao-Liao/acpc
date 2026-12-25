use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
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
#[cfg(target_os = "linux")]
use super::strings::{
    BRIDGE_SNAPSHOT_UNAVAILABLE, WORK_IDENTIFIER_UNAVAILABLE, WORK_REPLAY_FAILED,
};
use super::strings::{REMOTE_WORK_CLOSED, REMOTE_WORK_REPLACED};
use crate::local_routes::live_changes::LiveChanges;
use crate::{ApiError, DetailedError};

mod connections;
#[cfg(target_os = "linux")]
mod lifecycle;
mod works;

pub(super) const MAX_WORKS_PER_OWNER: usize = 16;
pub(super) const MAX_BUFFERED_EVENTS: usize = 4096;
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
    pub(super) changes: watch::Sender<()>,
    pub(super) closed: watch::Sender<bool>,
    pub(super) backend: WorkBackend,
}

pub(super) enum WorkBackend {
    Bridged(Arc<BridgedState>),
    #[cfg(target_os = "linux")]
    Hosted {
        session: LiveSession,
        store: LocalEventStore,
    },
}

pub(crate) struct BridgedState {
    pub(super) history: Mutex<BridgeHistory>,
    pub(super) outbound: mpsc::Sender<BridgeServerMessage>,
    pub(super) pending: Mutex<HashMap<Uuid, PendingReply>>,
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

pub(super) fn apply_summary_control_event(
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
            summary.harness = harness_id.clone();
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
        match bridged_state_of(&self) {
            Some(state) => {
                self.closed.send_replace(true);
                reject_pending(&state, StatusCode::GONE, REMOTE_WORK_CLOSED).await;
            }
            None => self.stop().await,
        }
    }
}

pub(super) async fn close_bridged(
    state: &Arc<BridgedState>,
    status: StatusCode,
    error: &'static str,
) {
    let _ = state.outbound.try_send(BridgeServerMessage::Close);
    reject_pending(state, status, error).await;
}

async fn reject_pending(state: &BridgedState, status: StatusCode, error: &'static str) {
    let mut pending = state.pending.lock().await;
    for (_, reply) in pending.drain() {
        let _ = reply.send(Err(ApiError(status, error).into()));
    }
}

#[cfg(target_os = "linux")]
impl WorkBackend {
    async fn stop(self) {
        match self {
            WorkBackend::Bridged(state) => {
                close_bridged(&state, StatusCode::GONE, REMOTE_WORK_CLOSED).await;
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
        let WorkBackend::Bridged(state) = self;
        close_bridged(&state, StatusCode::GONE, REMOTE_WORK_CLOSED).await;
    }
}

pub(crate) struct BridgedRegistration {
    pub owner: String,
    pub id: Uuid,
    pub title: String,
    pub harness: String,
    pub cwd: String,
    pub controls: SessionControls,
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

#[cfg(target_os = "linux")]
pub(super) async fn reclaim_bridge_history(
    entry: &WorkEntry,
) -> Result<(i64, BridgeHistory), ApiError> {
    match &entry.backend {
        WorkBackend::Bridged(previous) => Ok((
            entry.summary.created_at_ms,
            std::mem::take(&mut *previous.history.lock().await),
        )),
        WorkBackend::Hosted { .. } => {
            Err(ApiError(StatusCode::CONFLICT, WORK_IDENTIFIER_UNAVAILABLE))
        }
    }
}

#[cfg(not(target_os = "linux"))]
pub(super) async fn reclaim_bridge_history(
    entry: &WorkEntry,
) -> Result<(i64, BridgeHistory), ApiError> {
    let WorkBackend::Bridged(previous) = &entry.backend;
    Ok((
        entry.summary.created_at_ms,
        std::mem::take(&mut *previous.history.lock().await),
    ))
}

#[cfg(target_os = "linux")]
pub(super) async fn retire_previous(entry: &WorkEntry) {
    match &entry.backend {
        WorkBackend::Bridged(state) => {
            close_bridged(state, StatusCode::CONFLICT, REMOTE_WORK_REPLACED).await;
        }
        WorkBackend::Hosted { .. } => {}
    }
}

#[cfg(not(target_os = "linux"))]
pub(super) async fn retire_previous(entry: &WorkEntry) {
    let WorkBackend::Bridged(state) = &entry.backend;
    close_bridged(state, StatusCode::CONFLICT, REMOTE_WORK_REPLACED).await;
}

#[cfg(target_os = "linux")]
pub(super) fn bridged_state_of(entry: &WorkEntry) -> Option<Arc<BridgedState>> {
    match &entry.backend {
        WorkBackend::Bridged(state) => Some(Arc::clone(state)),
        WorkBackend::Hosted { .. } => None,
    }
}

#[cfg(not(target_os = "linux"))]
pub(super) fn bridged_state_of(entry: &WorkEntry) -> Option<Arc<BridgedState>> {
    let WorkBackend::Bridged(state) = &entry.backend;
    Some(Arc::clone(state))
}

pub(super) enum ReplaySource {
    Bridged(Arc<BridgedState>),
    #[cfg(target_os = "linux")]
    Hosted(LocalEventStore),
}

#[cfg(target_os = "linux")]
pub(super) fn replay_source_of(entry: &WorkEntry) -> ReplaySource {
    match &entry.backend {
        WorkBackend::Bridged(state) => ReplaySource::Bridged(Arc::clone(state)),
        WorkBackend::Hosted { store, .. } => ReplaySource::Hosted(store.clone()),
    }
}

#[cfg(not(target_os = "linux"))]
pub(super) fn replay_source_of(entry: &WorkEntry) -> ReplaySource {
    let WorkBackend::Bridged(state) = &entry.backend;
    ReplaySource::Bridged(Arc::clone(state))
}

#[cfg(target_os = "linux")]
pub(super) async fn replay_events(
    source: ReplaySource,
    id: Uuid,
    after_seq: i64,
) -> Result<Vec<SessionEvent>, ApiError> {
    match source {
        ReplaySource::Bridged(state) => {
            let history = state.history.lock().await;
            Ok(history.tail_after(after_seq, 128))
        }
        ReplaySource::Hosted(store) => store
            .replay(id, after_seq)
            .await
            .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, WORK_REPLAY_FAILED)),
    }
}

#[cfg(not(target_os = "linux"))]
pub(super) async fn replay_events(
    source: ReplaySource,
    _: Uuid,
    after_seq: i64,
) -> Result<Vec<SessionEvent>, ApiError> {
    let ReplaySource::Bridged(state) = source;
    let history = state.history.lock().await;
    Ok(history.tail_after(after_seq, 128))
}

#[cfg(target_os = "linux")]
pub(super) fn snapshot_bridged_state(entry: &WorkEntry) -> Result<Arc<BridgedState>, ApiError> {
    match &entry.backend {
        WorkBackend::Bridged(state) => Ok(Arc::clone(state)),
        WorkBackend::Hosted { .. } => {
            Err(ApiError(StatusCode::NOT_FOUND, BRIDGE_SNAPSHOT_UNAVAILABLE))
        }
    }
}

#[cfg(not(target_os = "linux"))]
pub(super) fn snapshot_bridged_state(entry: &WorkEntry) -> Result<Arc<BridgedState>, ApiError> {
    let WorkBackend::Bridged(state) = &entry.backend;
    Ok(Arc::clone(state))
}

pub(super) fn sanitize_title(input: &str, fallback: &str) -> String {
    let clean: String = input
        .chars()
        .filter(|ch| !ch.is_control())
        .take(160)
        .collect();
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        fallback.to_owned()
    } else {
        trimmed.to_owned()
    }
}

pub(super) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis() as i64)
}
