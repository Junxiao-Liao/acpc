use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(target_os = "linux")]
use acpc_core::{LiveSession, LocalEventStore};
use acpc_protocol::capabilities::SessionControls;
use acpc_protocol::events::{Event, SessionEvent};
use acpc_protocol::remote_work::{BridgeServerMessage, RemoteWorkOrigin, RemoteWorkSummary};
use axum::http::StatusCode;
use rust_i18n::t;
use serde_json::Value;
use tokio::sync::{Mutex, mpsc, oneshot, watch};
use uuid::Uuid;

use super::history::{BridgeEventRejection, BridgeHistory, BridgeSnapshot};
use super::notifications::maybe_push_event;
#[cfg(target_os = "linux")]
use super::strings::{
    BRIDGE_SNAPSHOT_UNAVAILABLE, FALLBACK_HOSTED_WORK_TITLE, HOSTED_WORK_LAUNCH_FAILED,
    HOSTED_WORK_RECORDING_FAILED, WORK_REPLAY_FAILED,
};
use super::strings::{
    FALLBACK_LOCAL_SESSION_TITLE, REMOTE_WORK_CLOSED, REMOTE_WORK_COMMAND_REJECTED,
    REMOTE_WORK_LIMIT_REACHED, REMOTE_WORK_NOT_FOUND, REMOTE_WORK_REGISTRATION_FAILED,
    REMOTE_WORK_REPLACED, WORK_IDENTIFIER_UNAVAILABLE,
};
use crate::ApiError;
#[cfg(target_os = "linux")]
use crate::hosted_runtime::HostedRuntime;
use crate::live_changes::LiveChanges;
use crate::web_push::WebPushService;

const MAX_WORKS_PER_OWNER: usize = 16;
const MAX_BUFFERED_EVENTS: usize = 4096;
#[cfg(target_os = "linux")]
const HOSTED_DEATH_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_secs(1);

type PendingReply = oneshot::Sender<Result<Value, ApiError>>;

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

pub(super) struct BridgedState {
    pub(super) history: Mutex<BridgeHistory>,
    pub(super) outbound: mpsc::Sender<BridgeServerMessage>,
    pub(super) pending: Mutex<HashMap<Uuid, PendingReply>>,
}

fn summary_control_update(update: &Value) -> bool {
    matches!(
        update
            .get("sessionUpdate")
            .and_then(Value::as_str),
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
        match self.backend {
            WorkBackend::Bridged(state) => {
                let _ = state.outbound.try_send(BridgeServerMessage::Close);
                let mut pending = state.pending.lock().await;
                for (_, reply) in pending.drain() {
                    let _ = reply.send(Err(ApiError(StatusCode::GONE, REMOTE_WORK_CLOSED)));
                }
            }
            #[cfg(target_os = "linux")]
            WorkBackend::Hosted { session, .. } => {
                session.stop().await;
            }
        }
    }
}

pub(super) struct BridgedRegistration {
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
                .map(|entry| async move { entry.stop().await }),
        )
        .await;
    }

    pub(crate) fn subscribe_live(&self, owner: &str) -> watch::Receiver<()> {
        self.inner.live.watch(owner)
    }

    fn notify_live(&self, owner: &str) {
        self.inner.live.notify(owner);
    }

    pub(super) async fn register_bridged(
        &self,
        registration: BridgedRegistration,
    ) -> Result<Arc<BridgedState>, ApiError> {
        let BridgedRegistration {
            owner,
            id,
            title,
            harness,
            cwd,
            controls,
            capabilities,
            outbound,
        } = registration;
        let owner_key = owner.clone();
        let mut works = self.inner.works.lock().await;
        let mut history = BridgeHistory::default();
        let mut created_at_ms = now_ms();
        if let Some(existing) = works.get(&id) {
            if existing.owner != owner {
                return Err(ApiError(StatusCode::CONFLICT, WORK_IDENTIFIER_UNAVAILABLE));
            }
            match &existing.backend {
                WorkBackend::Bridged(previous) => {
                    created_at_ms = existing.summary.created_at_ms;
                    history = std::mem::take(&mut *previous.history.lock().await);
                }
                #[cfg(target_os = "linux")]
                WorkBackend::Hosted { .. } => {
                    return Err(ApiError(StatusCode::CONFLICT, WORK_IDENTIFIER_UNAVAILABLE));
                }
            }
        }
        let owner_count = works.values().filter(|entry| entry.owner == owner).count();
        if !works.contains_key(&id) && owner_count >= MAX_WORKS_PER_OWNER {
            return Err(ApiError(StatusCode::CONFLICT, REMOTE_WORK_LIMIT_REACHED));
        }
        let resume_seq = history.head();
        if outbound
            .try_send(BridgeServerMessage::Registered {
                work_id: id,
                resume_seq,
            })
            .is_err()
        {
            return Err(ApiError(
                StatusCode::INTERNAL_SERVER_ERROR,
                REMOTE_WORK_REGISTRATION_FAILED,
            ));
        }
        let state = Arc::new(BridgedState {
            history: Mutex::new(history),
            outbound,
            pending: Mutex::new(HashMap::new()),
        });
        let summary = RemoteWorkSummary {
            id,
            title: sanitize_title(&title, &t!(FALLBACK_LOCAL_SESSION_TITLE)),
            harness: sanitize_title(&harness, "local"),
            cwd: sanitize_title(&cwd, "."),
            origin: RemoteWorkOrigin::Local,
            active: true,
            created_at_ms,
            controls,
            bridge_capabilities: capabilities,
        };
        let (changes, _) = watch::channel(());
        let (closed, _) = watch::channel(false);
        let previous = works.insert(
            id,
            WorkEntry {
                owner,
                summary,
                changes,
                closed,
                backend: WorkBackend::Bridged(Arc::clone(&state)),
            },
        );
        drop(works);
        if let Some(previous) = previous {
            previous.closed.send_replace(true);
            match &previous.backend {
                WorkBackend::Bridged(previous_state) => {
                    let _ = previous_state.outbound.try_send(BridgeServerMessage::Close);
                    let mut pending = previous_state.pending.lock().await;
                    for (_, reply) in pending.drain() {
                        let _ = reply.send(Err(ApiError(
                            StatusCode::CONFLICT,
                            REMOTE_WORK_REPLACED,
                        )));
                    }
                }
                #[cfg(target_os = "linux")]
                WorkBackend::Hosted { .. } => {}
            }
        }
        self.notify_live(&owner_key);
        Ok(state)
    }

    #[cfg(target_os = "linux")]
    pub(super) async fn create_hosted(
        &self,
        owner: String,
        title: String,
        runtime: HostedRuntime,
        push: Option<WebPushService>,
    ) -> Result<RemoteWorkSummary, ApiError> {
        let owner_key = owner.clone();
        {
            let works = self.inner.works.lock().await;
            let owner_count = works.values().filter(|entry| entry.owner == owner).count();
            if owner_count >= MAX_WORKS_PER_OWNER {
                return Err(ApiError(StatusCode::CONFLICT, REMOTE_WORK_LIMIT_REACHED));
            }
        }
        let id = Uuid::new_v4();
        let store = LocalEventStore::open_ephemeral().await.map_err(|_| {
            ApiError(
                StatusCode::INTERNAL_SERVER_ERROR,
                HOSTED_WORK_RECORDING_FAILED,
            )
        })?;
        let session = runtime
            .start_secret_chat()
            .await
            .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, HOSTED_WORK_LAUNCH_FAILED))?;
        let controls = session.controls().clone();
        let binding = Event::HarnessBound {
            harness_id: "hosted".to_owned(),
            native_session_id: session.native_id.clone(),
            cwd: Some("/workspace".to_owned()),
            model_id: controls.current_model.clone(),
        };
        let recorded = async {
            store.create(id, "/workspace").await?;
            store.append(id, binding).await?;
            Ok::<(), anyhow::Error>(())
        }
        .await;
        if recorded.is_err() {
            session.shutdown().await;
            return Err(ApiError(
                StatusCode::INTERNAL_SERVER_ERROR,
                HOSTED_WORK_RECORDING_FAILED,
            ));
        }
        let session = LiveSession::start_ephemeral(session, store.clone(), id);
        let summary = RemoteWorkSummary {
            id,
            title: sanitize_title(&title, &t!(FALLBACK_HOSTED_WORK_TITLE)),
            harness: "hosted".to_owned(),
            cwd: "/workspace".to_owned(),
            origin: RemoteWorkOrigin::Hosted,
            active: true,
            created_at_ms: now_ms(),
            controls,
            bridge_capabilities: vec!["set_mode".to_owned()],
        };
        let (changes, _) = watch::channel(());
        let (closed, closed_rx) = watch::channel(false);
        let changes_tx = changes.clone();
        let watcher_store = store.clone();
        let push_owner = owner.clone();
        let live = self.inner.live.clone();
        let live_owner = owner.clone();
        let watcher_session = session.clone();
        let watcher_works = Arc::clone(&self.inner);
        tokio::spawn(async move {
            let Ok(mut subscription) = watcher_store.subscribe(id, 0).await else {
                return;
            };
            let mut closed_watch = closed_rx;
            let mut death_poll = tokio::time::interval(HOSTED_DEATH_POLL_INTERVAL);
            loop {
                tokio::select! {
                    batch = subscription.next_batch() => {
                        let Ok(batch) = batch else {
                            break;
                        };
                        let mut controls_changed = false;
                        {
                            let mut works = watcher_works.works.lock().await;
                            if let Some(entry) = works.get_mut(&id) {
                                for event in batch.iter() {
                                    controls_changed |= apply_summary_control_event(
                                        &mut entry.summary,
                                        id,
                                        event,
                                    );
                                }
                            }
                        }
                        if controls_changed {
                            live.notify(&live_owner);
                        }
                        for event in batch.iter() {
                            if let Some(push) = &push {
                                maybe_push_event(push, &push_owner, id, &event.event);
                            }
                            changes_tx.send_replace(());
                            if matches!(event.event, Event::PermissionRequested { .. } | Event::ElicitationRequested { .. } | Event::PermissionResolved { .. } | Event::PermissionWithdrawn { .. } | Event::ElicitationResolved { .. }) {
                                live.notify(&live_owner);
                            }
                        }
                    }
                    _ = closed_watch.changed() => {
                        if *closed_watch.borrow() {
                            break;
                        }
                    }
                    _ = death_poll.tick() => {
                        if !watcher_session.is_finished().await {
                            continue;
                        }
                        {
                            let mut works = watcher_works.works.lock().await;
                            if let Some(entry) = works.get_mut(&id) {
                                entry.summary.active = false;
                                entry.changes.send_replace(());
                                entry.closed.send_replace(true);
                            }
                        }
                        live.notify(&live_owner);
                        break;
                    }
                }
            }
        });
        let entry = WorkEntry {
            owner,
            summary: summary.clone(),
            changes,
            closed,
            backend: WorkBackend::Hosted { session, store },
        };
        self.inner.works.lock().await.insert(id, entry);
        self.notify_live(&owner_key);
        Ok(summary)
    }

    pub(super) async fn push_bridged_event(
        &self,
        owner: &str,
        id: Uuid,
        state: &Arc<BridgedState>,
        event: SessionEvent,
        push: Option<&WebPushService>,
    ) -> Result<(), BridgeEventRejection> {
        let changes = {
            let mut works = self.inner.works.lock().await;
            let Some(entry) = works.get_mut(&id).filter(|entry| entry.owner == owner) else {
                return Err(BridgeEventRejection::Replaced);
            };
            if !matches!(&entry.backend, WorkBackend::Bridged(current) if Arc::ptr_eq(current, state))
            {
                return Err(BridgeEventRejection::Replaced);
            }
            state
                .history
                .lock()
                .await
                .push(event.clone(), id, MAX_BUFFERED_EVENTS)?;
            apply_summary_control_event(&mut entry.summary, id, &event);
            entry.changes.clone()
        };
        if let Some(push) = push {
            maybe_push_event(push, owner, id, &event.event);
        }
        changes.send_replace(());
        self.notify_live(owner);
        Ok(())
    }

    pub(super) async fn update_bridged_controls(
        &self,
        owner: &str,
        id: Uuid,
        state: &Arc<BridgedState>,
        controls: SessionControls,
    ) -> Result<(), BridgeEventRejection> {
        let mut works = self.inner.works.lock().await;
        let Some(entry) = works.get_mut(&id).filter(|entry| entry.owner == owner) else {
            return Err(BridgeEventRejection::Replaced);
        };
        if !matches!(&entry.backend, WorkBackend::Bridged(current) if Arc::ptr_eq(current, state)) {
            return Err(BridgeEventRejection::Replaced);
        }
        entry.summary.controls = controls;
        entry.changes.send_replace(());
        self.notify_live(owner);
        Ok(())
    }

    #[cfg(target_os = "linux")]
    pub(super) async fn update_hosted_controls(
        &self,
        owner: &str,
        id: Uuid,
        controls: SessionControls,
    ) -> Result<(), ApiError> {
        let changes = {
            let mut works = self.inner.works.lock().await;
            let Some(entry) = works.get_mut(&id).filter(|entry| entry.owner == owner) else {
                return Err(ApiError(StatusCode::NOT_FOUND, REMOTE_WORK_NOT_FOUND));
            };
            if !matches!(&entry.backend, WorkBackend::Hosted { .. }) {
                return Err(ApiError(StatusCode::NOT_FOUND, REMOTE_WORK_NOT_FOUND));
            }
            entry.summary.controls = controls;
            entry.changes.clone()
        };
        changes.send_replace(());
        self.notify_live(owner);
        Ok(())
    }

    pub(super) async fn complete_bridged_response(
        &self,
        owner: &str,
        id: Uuid,
        request_id: Uuid,
        ok: bool,
        payload: Value,
    ) {
        let state = {
            let works = self.inner.works.lock().await;
            let Some(entry) = works.get(&id).filter(|entry| entry.owner == owner) else {
                return;
            };
            match &entry.backend {
                WorkBackend::Bridged(state) => Some(Arc::clone(state)),
                #[cfg(target_os = "linux")]
                WorkBackend::Hosted { .. } => None,
            }
        };
        let Some(state) = state else {
            return;
        };
        if let Some(reply) = state.pending.lock().await.remove(&request_id) {
            let result = if ok {
                Ok(payload)
            } else {
                Err(ApiError(StatusCode::CONFLICT, REMOTE_WORK_COMMAND_REJECTED))
            };
            let _ = reply.send(result);
        }
    }

    pub(super) async fn disconnect_bridged(
        &self,
        owner: &str,
        id: Uuid,
        state: &Arc<BridgedState>,
    ) {
        let disconnected = {
            let mut works = self.inner.works.lock().await;
            let matches = works.get_mut(&id).is_some_and(|entry| {
                entry.owner == owner
                    && matches!(&entry.backend, WorkBackend::Bridged(current) if Arc::ptr_eq(current, state))
            });
            if matches {
                let entry = works.get_mut(&id);
                if let Some(entry) = entry {
                    entry.summary.active = false;
                    entry.changes.send_replace(());
                }
                true
            } else {
                false
            }
        };
        if disconnected {
            self.notify_live(owner);
        }
    }

    pub(super) async fn unregister_bridged(
        &self,
        owner: &str,
        id: Uuid,
        state: &Arc<BridgedState>,
    ) {
        let removed = {
            let mut works = self.inner.works.lock().await;
            let matches = works.get(&id).is_some_and(|entry| {
                entry.owner == owner
                    && matches!(&entry.backend, WorkBackend::Bridged(current) if Arc::ptr_eq(current, state))
            });
            if matches { works.remove(&id) } else { None }
        };
        if let Some(entry) = removed {
            entry.stop().await;
            self.notify_live(owner);
        }
    }

    pub(super) async fn list(&self, owner: &str) -> Vec<RemoteWorkSummary> {
        let works = self.inner.works.lock().await;
        let mut items: Vec<RemoteWorkSummary> = works
            .values()
            .filter(|entry| entry.owner == owner)
            .map(|entry| entry.summary.clone())
            .collect();
        items.sort_by_key(|item| std::cmp::Reverse(item.created_at_ms));
        items
    }

    pub(super) async fn summary(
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

    pub(super) async fn replay(
        &self,
        owner: &str,
        id: Uuid,
        after_seq: i64,
    ) -> Result<Vec<SessionEvent>, ApiError> {
        enum Source {
            Bridged(Arc<BridgedState>),
            #[cfg(target_os = "linux")]
            Hosted(LocalEventStore),
        }
        let source = {
            let works = self.inner.works.lock().await;
            let entry = works
                .get(&id)
                .filter(|entry| entry.owner == owner)
                .ok_or(ApiError(StatusCode::NOT_FOUND, REMOTE_WORK_NOT_FOUND))?;
            match &entry.backend {
                WorkBackend::Bridged(state) => Source::Bridged(Arc::clone(state)),
                #[cfg(target_os = "linux")]
                WorkBackend::Hosted { store, .. } => Source::Hosted(store.clone()),
            }
        };
        match source {
            Source::Bridged(state) => {
                let history = state.history.lock().await;
                Ok(history.tail_after(after_seq, 128))
            }
            #[cfg(target_os = "linux")]
            Source::Hosted(store) => store
                .replay(id, after_seq)
                .await
                .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, WORK_REPLAY_FAILED)),
        }
    }

    pub(super) async fn snapshot(&self, owner: &str, id: Uuid) -> Result<BridgeSnapshot, ApiError> {
        let state = {
            let works = self.inner.works.lock().await;
            let entry = works
                .get(&id)
                .filter(|entry| entry.owner == owner)
                .ok_or(ApiError(StatusCode::NOT_FOUND, REMOTE_WORK_NOT_FOUND))?;
            match &entry.backend {
                WorkBackend::Bridged(state) => Arc::clone(state),
                #[cfg(target_os = "linux")]
                WorkBackend::Hosted { .. } => {
                    return Err(ApiError(StatusCode::NOT_FOUND, BRIDGE_SNAPSHOT_UNAVAILABLE));
                }
            }
        };
        let history = state.history.lock().await;
        Ok(history.snapshot(id))
    }

    pub(super) async fn stream_handles(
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

    pub(super) async fn close(&self, owner: &str, id: Uuid) -> Result<(), ApiError> {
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

fn sanitize_title(input: &str, fallback: &str) -> String {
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

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}
