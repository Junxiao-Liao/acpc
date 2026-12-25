use std::collections::HashMap;
use std::sync::Arc;

use acpc_protocol::capabilities::SessionControls;
use acpc_protocol::events::SessionEvent;
use acpc_protocol::remote_work::{BridgeServerMessage, RemoteWorkOrigin, RemoteWorkSummary};
use axum::http::StatusCode;
use rust_i18n::t;
use serde_json::Value;
use tokio::sync::{Mutex, watch};
use uuid::Uuid;

use crate::remote_works::history::{BridgeEventRejection, BridgeHistory};
use crate::remote_works::notifications::maybe_push_event;
use crate::remote_works::store::{
    BridgedRegistration, BridgedState, RemoteWorks, WorkBackend, WorkEntry, bridged_state_of,
    now_ms, reclaim_bridge_history, retire_previous, sanitize_title,
};
use crate::remote_works::store::{MAX_BUFFERED_EVENTS, MAX_WORKS_PER_OWNER};
use crate::remote_works::strings::{
    FALLBACK_LOCAL_SESSION_TITLE, REMOTE_WORK_COMMAND_REJECTED, REMOTE_WORK_LIMIT_REACHED,
    REMOTE_WORK_REGISTRATION_FAILED, WORK_IDENTIFIER_UNAVAILABLE,
};
use crate::web_push::WebPushService;
use crate::{ApiError, DetailedError};

impl RemoteWorks {
    pub(crate) async fn register_bridged(
        &self,
        registration: BridgedRegistration,
    ) -> Result<Arc<BridgedState>, ApiError> {
        let BridgedRegistration {
            owner,
            id,
            title,
            harness,
            computer,
            cwd,
            controls,
            capabilities,
            outbound,
        } = registration;
        let owner_key = owner.clone();
        let mut works = self.inner.works.lock().await;
        let mut history = BridgeHistory::default();
        let mut unnamed = title.trim().is_empty();
        let now = now_ms();
        let mut summary = RemoteWorkSummary {
            id,
            title: sanitize_title(&title, &t!(FALLBACK_LOCAL_SESSION_TITLE)),
            harness: sanitize_title(&harness, "local"),
            computer: computer
                .map(|name| sanitize_title(&name, ""))
                .filter(|name| !name.is_empty()),
            cwd: sanitize_title(&cwd, "."),
            origin: RemoteWorkOrigin::Local,
            active: true,
            working: false,
            created_at_ms: now,
            last_activity_ms: now,
            controls,
            bridge_capabilities: capabilities,
        };
        if let Some(existing) = works.get(&id) {
            if existing.owner != owner {
                return Err(ApiError(StatusCode::CONFLICT, WORK_IDENTIFIER_UNAVAILABLE));
            }
            history = reclaim_bridge_history(existing).await?;
            if unnamed {
                summary.title.clone_from(&existing.summary.title);
                unnamed = existing.unnamed;
            }
            summary.working = existing.summary.working;
            summary.created_at_ms = existing.summary.created_at_ms;
            summary.last_activity_ms = existing.summary.last_activity_ms;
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
        let (changes, _) = watch::channel(());
        let (closed, _) = watch::channel(false);
        let previous = works.insert(
            id,
            WorkEntry {
                owner,
                summary,
                unnamed,
                changes,
                closed,
                backend: WorkBackend::Bridged(Arc::clone(&state)),
            },
        );
        drop(works);
        if let Some(previous) = previous {
            previous.closed.send_replace(true);
            retire_previous(&previous).await;
        }
        self.notify_live(&owner_key);
        Ok(state)
    }

    pub(crate) async fn push_bridged_event(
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
            entry.follow(id, &event);
            entry.changes.clone()
        };
        if let Some(push) = push {
            maybe_push_event(push, owner, id, &event.event);
        }
        changes.send_replace(());
        self.notify_live(owner);
        Ok(())
    }

    pub(crate) async fn update_bridged_controls(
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

    pub(crate) async fn complete_bridged_response(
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
            bridged_state_of(entry)
        };
        let Some(state) = state else {
            return;
        };
        if let Some(reply) = state.pending.lock().await.remove(&request_id) {
            let result = if ok {
                Ok(payload)
            } else {
                let reason = payload.get("error").and_then(Value::as_str);
                Err(DetailedError::because(
                    StatusCode::CONFLICT,
                    REMOTE_WORK_COMMAND_REJECTED,
                    reason.unwrap_or_default(),
                ))
            };
            let _ = reply.send(result);
        }
    }

    pub(crate) async fn disconnect_bridged(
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

    pub(crate) async fn unregister_bridged(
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
}
