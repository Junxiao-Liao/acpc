use std::collections::BTreeMap;
use std::sync::Arc;

use acpc_protocol::capabilities::SessionControls;
use acpc_protocol::remote_work::{
    BRIDGE_MESSAGE_BYTES, BridgeServerMessage, RemoteWorkOrigin, RemoteWorkSummary,
};
use axum::http::StatusCode;
use rust_i18n::t;
use serde_json::Value;
use tokio::sync::watch;
use uuid::Uuid;

use crate::remote_works::history::{BridgeEventRejection, BridgeHistory};
use crate::remote_works::notifications::push_decision;
use crate::remote_works::store::room::make_room;
use crate::remote_works::store::{
    Bridged, BridgedRegistration, BridgedState, RemoteWorks, WorkBackend, WorkEntry, folder_name,
    now_ms, short_name,
};
use crate::remote_works::stored_event::BridgedEvent;
use crate::remote_works::strings::{
    FALLBACK_LOCAL_SESSION_TITLE, REMOTE_WORK_COMMAND_REJECTED, REMOTE_WORK_DISCONNECTED,
    REMOTE_WORK_REGISTRATION_FAILED, REMOTE_WORK_REPLACED, WORK_IDENTIFIER_UNAVAILABLE,
};
use crate::web_push::WebPushService;
use crate::{ApiError, DetailedError};

impl RemoteWorks {
    pub(crate) async fn register_bridged(
        &self,
        registration: BridgedRegistration,
    ) -> Result<(Arc<BridgedState>, i64), ApiError> {
        let owner = registration.owner.clone();
        let (state, resume_seq, previous) = {
            let mut works = self.inner.works.lock().await;
            replace_bridged(&mut works, registration)?
        };
        if let Some(previous) = previous {
            previous.closed.send_replace(true);
            if let Some(bridged) = previous.backend.bridged() {
                bridged
                    .state
                    .close(StatusCode::CONFLICT, REMOTE_WORK_REPLACED);
            }
        }
        self.notify_live(&owner);
        Ok((state, resume_seq))
    }

    pub(crate) async fn push_bridged_event(
        &self,
        owner: &str,
        id: Uuid,
        state: &Arc<BridgedState>,
        event: BridgedEvent,
    ) -> Result<i64, BridgeEventRejection> {
        let mut works = self.inner.works.lock().await;
        let entry = connected_entry(&mut works, owner, id, state)?;
        let head = {
            let bridged = entry
                .backend
                .bridged_mut()
                .ok_or(BridgeEventRejection::Replaced)?;
            bridged.history.push(&event, id)?;
            bridged.history.head()
        };
        entry.summary.last_activity_ms = now_ms();
        if let Some(known) = &event.known {
            entry.follow(id, known);
        }
        entry.changes.send_replace(());
        make_room(&mut works, owner);
        drop(works);
        self.notify_live(owner);
        Ok(head)
    }

    pub(crate) async fn push_open_decisions(
        &self,
        owner: &str,
        id: Uuid,
        push: Option<&WebPushService>,
    ) {
        let waiting = {
            let mut works = self.inner.works.lock().await;
            works
                .get_mut(&id)
                .filter(|entry| entry.owner == owner)
                .and_then(|entry| entry.backend.bridged_mut())
                .map(|bridged| bridged.history.decisions_to_push())
        };
        if let Some(push) = push {
            for decision in waiting.unwrap_or_default() {
                push_decision(push, owner, &decision);
            }
        }
    }

    pub(crate) async fn update_bridged_controls(
        &self,
        owner: &str,
        id: Uuid,
        state: &Arc<BridgedState>,
        controls: SessionControls,
        controls_bytes: usize,
    ) -> Result<(), BridgeEventRejection> {
        let mut works = self.inner.works.lock().await;
        let entry = connected_entry(&mut works, owner, id, state)?;
        entry.summary.controls = controls;
        if let Some(bridged) = entry.backend.bridged_mut() {
            bridged.controls_bytes = controls_bytes;
        }
        entry.changes.send_replace(());
        make_room(&mut works, owner);
        drop(works);
        self.notify_live(owner);
        Ok(())
    }

    pub(crate) fn complete_bridged_response(
        state: &BridgedState,
        request_id: Uuid,
        ok: bool,
        payload: Value,
    ) {
        if let Some(reply) = state.take_pending(request_id) {
            let result = if ok {
                Ok(payload)
            } else {
                let reason = payload.get("error").and_then(Value::as_str);
                let reason = reason.unwrap_or_default().to_owned();
                Err(DetailedError::because(
                    StatusCode::CONFLICT,
                    REMOTE_WORK_COMMAND_REJECTED,
                    anyhow::Error::msg(reason),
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
        {
            let mut works = self.inner.works.lock().await;
            if let Ok(entry) = connected_entry(&mut works, owner, id, state) {
                entry.summary.active = false;
                entry.changes.send_replace(());
            }
        }
        state.reject_pending(StatusCode::GONE, REMOTE_WORK_DISCONNECTED);
        self.notify_live(owner);
    }

    pub(crate) async fn unregister_bridged(
        &self,
        owner: &str,
        id: Uuid,
        state: &Arc<BridgedState>,
    ) {
        let removed = {
            let mut works = self.inner.works.lock().await;
            connected_entry(&mut works, owner, id, state)
                .is_ok()
                .then(|| works.remove(&id))
                .flatten()
        };
        if let Some(entry) = removed {
            entry.stop().await;
            self.notify_live(owner);
        }
        state.reject_pending(StatusCode::GONE, REMOTE_WORK_DISCONNECTED);
    }
}

fn replace_bridged(
    works: &mut BTreeMap<Uuid, WorkEntry>,
    registration: BridgedRegistration,
) -> Result<(Arc<BridgedState>, i64, Option<WorkEntry>), ApiError> {
    let id = registration.id;
    let owner = registration.owner.clone();
    let outbound = registration.outbound.clone();
    let controls_bytes = registration.controls_bytes;
    let unavailable = || ApiError(StatusCode::CONFLICT, WORK_IDENTIFIER_UNAVAILABLE);
    let resume_seq = match works.get(&id) {
        None => 0,
        Some(existing) if existing.owner == owner => existing
            .backend
            .bridged()
            .ok_or_else(unavailable)?
            .history
            .head(),
        Some(_) => return Err(unavailable()),
    };
    outbound
        .try_send(BridgeServerMessage::Registered {
            work_id: id,
            resume_seq,
            max_message_bytes: BRIDGE_MESSAGE_BYTES,
        })
        .map_err(|_| {
            ApiError(
                StatusCode::INTERNAL_SERVER_ERROR,
                REMOTE_WORK_REGISTRATION_FAILED,
            )
        })?;
    let mut previous = works.remove(&id);
    let state = Arc::new(BridgedState::new(outbound));
    let history = previous
        .as_mut()
        .and_then(|entry| entry.backend.bridged_mut())
        .map_or_else(BridgeHistory::default, |bridged| {
            std::mem::take(&mut bridged.history)
        });
    let unnamed =
        registration.title.trim().is_empty() && previous.as_ref().is_none_or(|entry| entry.unnamed);
    works.insert(
        id,
        WorkEntry {
            owner: owner.clone(),
            summary: summary_of(registration, previous.as_ref().map(|entry| &entry.summary)),
            unnamed,
            changes: watch::channel(()).0,
            closed: watch::channel(false).0,
            backend: WorkBackend::Bridged(Bridged {
                state: Arc::clone(&state),
                history,
                controls_bytes,
            }),
        },
    );
    make_room(works, &owner);
    Ok((state, resume_seq, previous))
}

fn connected_entry<'works>(
    works: &'works mut BTreeMap<Uuid, WorkEntry>,
    owner: &str,
    id: Uuid,
    state: &Arc<BridgedState>,
) -> Result<&'works mut WorkEntry, BridgeEventRejection> {
    works
        .get_mut(&id)
        .filter(|entry| entry.owner == owner)
        .filter(|entry| {
            let current = entry.backend.bridged();
            current.is_some_and(|bridged| Arc::ptr_eq(&bridged.state, state))
        })
        .ok_or(BridgeEventRejection::Replaced)
}

fn summary_of(
    registration: BridgedRegistration,
    previous: Option<&RemoteWorkSummary>,
) -> RemoteWorkSummary {
    let now = now_ms();
    let title = match previous {
        Some(previous) if registration.title.trim().is_empty() => previous.title.clone(),
        _ => short_name(&registration.title, &t!(FALLBACK_LOCAL_SESSION_TITLE)),
    };
    RemoteWorkSummary {
        id: registration.id,
        title,
        harness: short_name(&registration.harness, "local"),
        computer: registration
            .computer
            .map(|name| short_name(&name, ""))
            .filter(|name| !name.is_empty()),
        cwd: folder_name(&registration.cwd),
        origin: RemoteWorkOrigin::Local,
        active: true,
        working: previous.is_some_and(|previous| previous.working),
        created_at_ms: previous.map_or(now, |previous| previous.created_at_ms),
        last_activity_ms: previous.map_or(now, |previous| previous.last_activity_ms),
        controls: registration.controls,
        bridge_capabilities: registration.capabilities,
    }
}
