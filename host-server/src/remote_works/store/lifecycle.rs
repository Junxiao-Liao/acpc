use std::sync::Arc;

use acpc_core::{LiveSession, LocalEventStore};
use acpc_protocol::capabilities::SessionControls;
use acpc_protocol::events::Event;
use acpc_protocol::remote_work::RemoteWorkOrigin;
use acpc_protocol::remote_work::RemoteWorkSummary;
use axum::http::StatusCode;
use rust_i18n::t;
use tokio::sync::watch;
use uuid::Uuid;

use crate::ApiError;
use crate::hosted_runtime::HostedRuntime;
use crate::local_routes::live_changes::LiveChanges;
use crate::remote_works::notifications::maybe_push_event;
use crate::remote_works::store::{
    HOSTED_DEATH_POLL_INTERVAL, Inner, MAX_WORKS_PER_OWNER, RemoteWorks, WorkBackend, WorkEntry,
    apply_summary_control_event, now_ms, sanitize_title,
};
use crate::remote_works::strings::{
    FALLBACK_HOSTED_WORK_TITLE, HOSTED_WORK_LAUNCH_FAILED, HOSTED_WORK_RECORDING_FAILED,
    REMOTE_WORK_LIMIT_REACHED, REMOTE_WORK_NOT_FOUND,
};
use crate::web_push::WebPushService;

impl RemoteWorks {
    pub(crate) async fn create_hosted(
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
        let created_at_ms = now_ms();
        let summary = RemoteWorkSummary {
            id,
            title: sanitize_title(&title, &t!(FALLBACK_HOSTED_WORK_TITLE)),
            harness: "hosted".to_owned(),
            cwd: "/workspace".to_owned(),
            origin: RemoteWorkOrigin::Hosted,
            active: true,
            created_at_ms,
            last_activity_ms: created_at_ms,
            controls,
            bridge_capabilities: vec!["set_mode".to_owned()],
        };
        let (changes, _) = watch::channel(());
        let (closed, closed_rx) = watch::channel(false);
        spawn_hosted_watcher(HostedWatcher {
            id,
            store: store.clone(),
            session: session.clone(),
            works: Arc::clone(&self.inner),
            changes: changes.clone(),
            closed: closed_rx,
            push,
            owner: owner.clone(),
            live: self.inner.live.clone(),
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

    pub(crate) async fn update_hosted_controls(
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
}

struct HostedWatcher {
    id: Uuid,
    store: LocalEventStore,
    session: LiveSession,
    works: Arc<Inner>,
    changes: watch::Sender<()>,
    closed: watch::Receiver<bool>,
    push: Option<WebPushService>,
    owner: String,
    live: LiveChanges,
}

fn spawn_hosted_watcher(watcher: HostedWatcher) {
    let HostedWatcher {
        id,
        store,
        session,
        works,
        changes,
        closed,
        push,
        owner,
        live,
    } = watcher;
    tokio::spawn(async move {
        let Ok(mut subscription) = store.subscribe(id, 0).await else {
            return;
        };
        let mut closed_watch = closed;
        let mut death_poll = tokio::time::interval(HOSTED_DEATH_POLL_INTERVAL);
        loop {
            tokio::select! {
                batch = subscription.next_batch() => {
                    let Ok(batch) = batch else {
                        break;
                    };
                    let mut controls_changed = false;
                    {
                        let mut works = works.works.lock().await;
                        if let Some(entry) = works.get_mut(&id) {
                            entry.summary.last_activity_ms = now_ms();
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
                        live.notify(&owner);
                    }
                    for event in batch.iter() {
                        if let Some(push) = &push {
                            maybe_push_event(push, &owner, id, &event.event);
                        }
                        changes.send_replace(());
                        if matches!(event.event, Event::PermissionRequested { .. } | Event::ElicitationRequested { .. } | Event::PermissionResolved { .. } | Event::PermissionWithdrawn { .. } | Event::ElicitationResolved { .. }) {
                            live.notify(&owner);
                        }
                    }
                }
                _ = closed_watch.changed() => {
                    if *closed_watch.borrow() {
                        break;
                    }
                }
                _ = death_poll.tick() => {
                    if !session.is_finished().await {
                        continue;
                    }
                    {
                        let mut works = works.works.lock().await;
                        if let Some(entry) = works.get_mut(&id) {
                            entry.summary.active = false;
                            entry.changes.send_replace(());
                            entry.closed.send_replace(true);
                        }
                    }
                    live.notify(&owner);
                    break;
                }
            }
        }
    });
}
