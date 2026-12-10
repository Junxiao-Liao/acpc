use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[cfg(target_os = "linux")]
use acpc_core::{LiveSession, LocalEventStore};
use acpc_protocol::capabilities::SessionControls;
use acpc_protocol::events::{Event, SessionEvent};
use acpc_protocol::remote_work::{BridgeServerMessage, RemoteWorkOrigin, RemoteWorkSummary};
use axum::http::StatusCode;
use serde_json::Value;
#[cfg(target_os = "linux")]
use serde_json::json;
use tokio::sync::{Mutex, mpsc, oneshot, watch};
use tokio::time::timeout;
use uuid::Uuid;

use crate::ApiError;
#[cfg(target_os = "linux")]
use crate::hosted_runtime::HostedRuntime;
use crate::web_push::WebPushService;

const MAX_WORKS_PER_OWNER: usize = 16;
const MAX_BUFFERED_EVENTS: usize = 4096;
const BRIDGE_RPC_TIMEOUT: Duration = Duration::from_secs(30);

type PendingReply = oneshot::Sender<Result<Value, ApiError>>;

#[derive(Clone, Default)]
pub(crate) struct RemoteWorks {
    inner: Arc<Inner>,
}

#[derive(Default)]
struct Inner {
    works: Mutex<BTreeMap<Uuid, WorkEntry>>,
}

struct WorkEntry {
    owner: String,
    summary: RemoteWorkSummary,
    changes: watch::Sender<()>,
    closed: watch::Sender<bool>,
    backend: WorkBackend,
}

enum WorkBackend {
    Bridged(Arc<BridgedState>),
    #[cfg(target_os = "linux")]
    Hosted {
        session: LiveSession,
        store: LocalEventStore,
    },
}

pub(super) struct BridgedState {
    events: Mutex<VecDeque<SessionEvent>>,
    outbound: mpsc::Sender<BridgeServerMessage>,
    pending: Mutex<HashMap<Uuid, PendingReply>>,
}

impl WorkEntry {
    async fn stop(self) {
        self.closed.send_replace(true);
        match self.backend {
            WorkBackend::Bridged(state) => {
                let _ = state.outbound.try_send(BridgeServerMessage::Close);
                let mut pending = state.pending.lock().await;
                for (_, reply) in pending.drain() {
                    let _ = reply.send(Err(ApiError(StatusCode::GONE, "remote work closed")));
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
    pub outbound: mpsc::Sender<BridgeServerMessage>,
}

impl RemoteWorks {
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
            outbound,
        } = registration;
        let mut works = self.inner.works.lock().await;
        if let Some(existing) = works.get(&id)
            && existing.owner != owner
        {
            return Err(ApiError(
                StatusCode::CONFLICT,
                "work identifier unavailable",
            ));
        }
        let owner_count = works.values().filter(|entry| entry.owner == owner).count();
        if !works.contains_key(&id) && owner_count >= MAX_WORKS_PER_OWNER {
            return Err(ApiError(StatusCode::CONFLICT, "remote work limit reached"));
        }
        let state = Arc::new(BridgedState {
            events: Mutex::new(VecDeque::new()),
            outbound,
            pending: Mutex::new(HashMap::new()),
        });
        let summary = RemoteWorkSummary {
            id,
            title: sanitize_title(&title, "Local session"),
            harness: sanitize_title(&harness, "local"),
            cwd: sanitize_title(&cwd, "."),
            origin: RemoteWorkOrigin::Local,
            active: true,
            created_at_ms: now_ms(),
            controls,
        };
        let (changes, _) = watch::channel(());
        let (closed, _) = watch::channel(false);
        if let Some(previous) = works.insert(
            id,
            WorkEntry {
                owner,
                summary,
                changes,
                closed,
                backend: WorkBackend::Bridged(Arc::clone(&state)),
            },
        ) {
            previous.closed.send_replace(true);
        }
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
        {
            let works = self.inner.works.lock().await;
            let owner_count = works.values().filter(|entry| entry.owner == owner).count();
            if owner_count >= MAX_WORKS_PER_OWNER {
                return Err(ApiError(StatusCode::CONFLICT, "remote work limit reached"));
            }
        }
        let id = Uuid::new_v4();
        let store = LocalEventStore::open_ephemeral().await.map_err(|_| {
            ApiError(
                StatusCode::INTERNAL_SERVER_ERROR,
                "hosted work recording failed",
            )
        })?;
        let session = runtime.start_secret_chat().await.map_err(|_| {
            ApiError(
                StatusCode::INTERNAL_SERVER_ERROR,
                "hosted work launch failed",
            )
        })?;
        let controls = session.controls().clone();
        let binding = Event::HarnessBound {
            harness_id: "hosted".to_owned(),
            native_session_id: session.native_id.clone(),
            cwd: Some("/workspace".to_owned()),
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
                "hosted work recording failed",
            ));
        }
        let session = LiveSession::start_ephemeral(session, store.clone(), id);
        let summary = RemoteWorkSummary {
            id,
            title: sanitize_title(&title, "Hosted Agentic Work"),
            harness: "hosted".to_owned(),
            cwd: "/workspace".to_owned(),
            origin: RemoteWorkOrigin::Hosted,
            active: true,
            created_at_ms: now_ms(),
            controls,
        };
        let (changes, _) = watch::channel(());
        let (closed, closed_rx) = watch::channel(false);
        let changes_tx = changes.clone();
        let watcher_store = store.clone();
        let push_owner = owner.clone();
        tokio::spawn(async move {
            let mut cursor = 0i64;
            let mut store_watch = watcher_store.watch();
            let mut closed_watch = closed_rx;
            loop {
                if let Ok(events) = watcher_store.replay(id, cursor).await {
                    for event in events {
                        cursor = cursor.max(event.seq);
                        if let Some(push) = &push {
                            maybe_push_event(push, &push_owner, id, &event.event);
                        }
                        changes_tx.send_replace(());
                    }
                }
                tokio::select! {
                    changed = store_watch.changed() => {
                        if changed.is_err() {
                            break;
                        }
                    }
                    _ = closed_watch.changed() => {
                        if *closed_watch.borrow() {
                            break;
                        }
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
        Ok(summary)
    }

    pub(super) async fn push_bridged_event(
        &self,
        owner: &str,
        id: Uuid,
        event: SessionEvent,
        push: Option<&WebPushService>,
    ) {
        let state = {
            let mut works = self.inner.works.lock().await;
            let Some(entry) = works.get_mut(&id).filter(|entry| entry.owner == owner) else {
                return;
            };
            if let Event::HarnessBound { harness_id, .. } = &event.event {
                entry.summary.harness = harness_id.clone();
            } else if let Event::AgentUpdate { update } = &event.event {
                entry.summary.controls.apply_session_update(update);
            }
            let changes = entry.changes.clone();
            match &entry.backend {
                WorkBackend::Bridged(state) => Some((Arc::clone(state), changes)),
                #[cfg(target_os = "linux")]
                WorkBackend::Hosted { .. } => None,
            }
        };
        let Some((state, changes)) = state else {
            return;
        };
        if let Some(push) = push {
            maybe_push_event(push, owner, id, &event.event);
        }
        let mut events = state.events.lock().await;
        if events.back().is_some_and(|last| event.seq <= last.seq) {
            return;
        }
        if events.len() >= MAX_BUFFERED_EVENTS {
            events.pop_front();
        }
        events.push_back(event);
        changes.send_replace(());
    }

    pub(super) async fn update_bridged_controls(
        &self,
        owner: &str,
        id: Uuid,
        controls: SessionControls,
    ) {
        let mut works = self.inner.works.lock().await;
        if let Some(entry) = works.get_mut(&id).filter(|entry| entry.owner == owner) {
            entry.summary.controls = controls;
            entry.changes.send_replace(());
        }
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
                Err(ApiError(
                    StatusCode::CONFLICT,
                    "remote work command rejected",
                ))
            };
            let _ = reply.send(result);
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
            .ok_or(ApiError(StatusCode::NOT_FOUND, "remote work not found"))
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
                .ok_or(ApiError(StatusCode::NOT_FOUND, "remote work not found"))?;
            match &entry.backend {
                WorkBackend::Bridged(state) => Source::Bridged(Arc::clone(state)),
                #[cfg(target_os = "linux")]
                WorkBackend::Hosted { store, .. } => Source::Hosted(store.clone()),
            }
        };
        match source {
            Source::Bridged(state) => {
                let events = state.events.lock().await;
                Ok(events
                    .iter()
                    .filter(|event| event.seq > after_seq)
                    .take(128)
                    .cloned()
                    .collect())
            }
            #[cfg(target_os = "linux")]
            Source::Hosted(store) => store
                .replay(id, after_seq)
                .await
                .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "work replay failed")),
        }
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
            .ok_or(ApiError(StatusCode::NOT_FOUND, "remote work not found"))?;
        Ok((entry.changes.subscribe(), entry.closed.subscribe()))
    }

    pub(super) async fn dispatch(
        &self,
        owner: &str,
        id: Uuid,
        command: BridgeServerMessage,
    ) -> Result<Value, ApiError> {
        enum Target {
            Bridged(Arc<BridgedState>),
            #[cfg(target_os = "linux")]
            Hosted(LiveSession),
        }
        let target = {
            let works = self.inner.works.lock().await;
            let entry = works
                .get(&id)
                .filter(|entry| entry.owner == owner)
                .ok_or(ApiError(StatusCode::NOT_FOUND, "remote work not found"))?;
            match &entry.backend {
                WorkBackend::Bridged(state) => Target::Bridged(Arc::clone(state)),
                #[cfg(target_os = "linux")]
                WorkBackend::Hosted { session, .. } => Target::Hosted(session.clone()),
            }
        };
        match target {
            Target::Bridged(state) => {
                let request_id = match &command {
                    BridgeServerMessage::SubmitPrompt { request_id, .. }
                    | BridgeServerMessage::CancelTurn { request_id, .. }
                    | BridgeServerMessage::ResolvePermission { request_id, .. }
                    | BridgeServerMessage::ResolveForm { request_id, .. }
                    | BridgeServerMessage::SwitchHarness { request_id, .. }
                    | BridgeServerMessage::SetModel { request_id, .. } => *request_id,
                    _ => return Err(ApiError(StatusCode::BAD_REQUEST, "invalid remote command")),
                };
                let (tx, rx) = oneshot::channel();
                state.pending.lock().await.insert(request_id, tx);
                if state.outbound.send(command).await.is_err() {
                    state.pending.lock().await.remove(&request_id);
                    return Err(ApiError(StatusCode::GONE, "remote work disconnected"));
                }
                match timeout(BRIDGE_RPC_TIMEOUT, rx).await {
                    Ok(Ok(result)) => result,
                    Ok(Err(_)) => Err(ApiError(StatusCode::GONE, "remote work disconnected")),
                    Err(_) => {
                        state.pending.lock().await.remove(&request_id);
                        Err(ApiError(
                            StatusCode::GATEWAY_TIMEOUT,
                            "remote work timed out",
                        ))
                    }
                }
            }
            #[cfg(target_os = "linux")]
            Target::Hosted(session) => match command {
                BridgeServerMessage::SubmitPrompt { text, .. } => {
                    let turn_id = session
                        .submit(text)
                        .await
                        .map_err(|_| ApiError(StatusCode::CONFLICT, "prompt not accepted"))?;
                    Ok(json!({"turn_id": turn_id}))
                }
                BridgeServerMessage::CancelTurn { turn_id, .. } => {
                    let requested = session.cancel(turn_id).await.map_err(|_| {
                        ApiError(StatusCode::INTERNAL_SERVER_ERROR, "cancel failed")
                    })?;
                    Ok(json!({"requested": requested}))
                }
                BridgeServerMessage::ResolvePermission {
                    decision_id,
                    decision,
                    ..
                } => {
                    let status = session
                        .broker()
                        .resolve(decision_id, decision)
                        .await
                        .map_err(|_| {
                            ApiError(StatusCode::INTERNAL_SERVER_ERROR, "decision failed")
                        })?;
                    Ok(json!({"status": status}))
                }
                BridgeServerMessage::ResolveForm {
                    decision_id,
                    decision,
                    ..
                } => {
                    let status = session
                        .broker()
                        .resolve_form(decision_id, decision)
                        .await
                        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "form failed"))?;
                    Ok(json!({"status": status}))
                }
                BridgeServerMessage::SetModel { model_id, .. } => {
                    session
                        .set_model(model_id.clone())
                        .await
                        .map_err(|_| ApiError(StatusCode::CONFLICT, "model change rejected"))?;
                    Ok(json!({"model": model_id}))
                }
                BridgeServerMessage::SwitchHarness { .. } => Err(ApiError(
                    StatusCode::NOT_IMPLEMENTED,
                    "hosted work harness switching is unavailable",
                )),
                _ => Err(ApiError(StatusCode::BAD_REQUEST, "invalid command")),
            },
        }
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
            return Err(ApiError(StatusCode::NOT_FOUND, "remote work not found"));
        };
        entry.stop().await;
        Ok(())
    }
}

fn maybe_push_event(push: &WebPushService, owner: &str, work_id: Uuid, event: &Event) {
    match event {
        Event::PermissionRequested { card } => {
            push.notify_owner(
                owner,
                "Approval needed in acpc".to_owned(),
                card.title.clone(),
                format!("acpc-perm-{work_id}-{}", card.decision_id),
            );
        }
        Event::ElicitationRequested { card } => {
            push.notify_owner(
                owner,
                "Input requested in acpc".to_owned(),
                card.message.clone(),
                format!("acpc-form-{work_id}-{}", card.decision_id),
            );
        }
        _ => {}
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
