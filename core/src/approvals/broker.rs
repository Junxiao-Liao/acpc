use std::collections::{BTreeMap, HashSet, VecDeque};
use std::sync::Arc;

use acpc_protocol::approvals::{DecisionAcknowledgment, PermissionCard, PermissionDecision};
use acpc_protocol::events::{Event, SessionEvent};
use serde_json::Value;
use tokio::sync::{Mutex, broadcast, oneshot};
use uuid::Uuid;

use crate::approvals::permission_request::{parse_request, reply};
use crate::local_events::LocalEventStore;

const PENDING_LIMIT: usize = 16;
const GRANT_LIMIT: usize = 128;
const RESOLVED_LIMIT: usize = 512;

#[derive(Clone)]
pub struct DecisionBroker {
    store: LocalEventStore,
    logical_session_id: Uuid,
    state: Arc<Mutex<DecisionState>>,
    notifications: broadcast::Sender<SessionEvent>,
}

struct DecisionState {
    pending: BTreeMap<Uuid, PendingDecision>,
    resolved: VecDeque<Uuid>,
    grants: HashSet<[u8; 32]>,
}

struct PendingDecision {
    rpc_id: Value,
    card: PermissionCard,
    allow_once: Option<String>,
    reject_once: Option<String>,
    exact_action: Option<[u8; 32]>,
    response: oneshot::Sender<Value>,
}

pub(crate) enum ApprovalOpening {
    Reply(Value),
    Pending {
        decision_id: Uuid,
        response: oneshot::Receiver<Value>,
    },
    Ignored,
}

impl DecisionBroker {
    pub fn new(store: LocalEventStore, session_id: Uuid) -> Self {
        let (notifications, _) = broadcast::channel(64);
        Self {
            store,
            logical_session_id: session_id,
            state: Arc::new(Mutex::new(DecisionState {
                pending: BTreeMap::new(),
                resolved: VecDeque::new(),
                grants: HashSet::new(),
            })),
            notifications,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<SessionEvent> {
        self.notifications.subscribe()
    }

    pub async fn pending(&self) -> Vec<PermissionCard> {
        self.state
            .lock()
            .await
            .pending
            .values()
            .map(|pending| pending.card.clone())
            .collect()
    }

    pub async fn resolve(
        &self,
        id: Uuid,
        decision: PermissionDecision,
    ) -> anyhow::Result<DecisionAcknowledgment> {
        let mut state = self.state.lock().await;
        if state.resolved.contains(&id) {
            return Ok(DecisionAcknowledgment::AlreadyResolved);
        }
        let Some(pending) = state.pending.get(&id) else {
            return Ok(DecisionAcknowledgment::Unknown);
        };
        let (option, exact_action) = match decision {
            PermissionDecision::Approve => {
                let Some(option) = pending.allow_once.clone() else {
                    return Ok(DecisionAcknowledgment::Invalid);
                };
                (Some(option), None)
            }
            PermissionDecision::AlwaysThisSession => {
                let (Some(option), Some(action)) =
                    (pending.allow_once.clone(), pending.exact_action)
                else {
                    return Ok(DecisionAcknowledgment::Invalid);
                };
                if state.grants.len() >= GRANT_LIMIT {
                    return Ok(DecisionAcknowledgment::Invalid);
                }
                (Some(option), Some(action))
            }
            PermissionDecision::Deny => (pending.reject_once.clone(), None),
            PermissionDecision::Cancel => (None, None),
        };
        let event = self
            .store
            .append(
                self.logical_session_id,
                Event::PermissionResolved {
                    decision_id: id,
                    decision,
                },
            )
            .await?;
        let Some(pending) = state.pending.remove(&id) else {
            return Ok(DecisionAcknowledgment::AlreadyResolved);
        };
        if let Some(action) = exact_action {
            state.grants.insert(action);
        }
        state.resolved.push_back(id);
        while state.resolved.len() > RESOLVED_LIMIT {
            state.resolved.pop_front();
        }
        let _ = self.notifications.send(event);
        let _ = pending
            .response
            .send(reply(pending.rpc_id, option.as_deref()));
        Ok(DecisionAcknowledgment::Resolved)
    }

    pub(crate) async fn open_request(
        &self,
        rpc_id: Value,
        params: &Value,
        version: acpc_protocol::negotiation::Version,
    ) -> anyhow::Result<ApprovalOpening> {
        let mut state = self.state.lock().await;
        if state
            .pending
            .values()
            .any(|pending| pending.rpc_id == rpc_id)
        {
            return Ok(ApprovalOpening::Ignored);
        }
        let Some(request) = parse_request(rpc_id.clone(), params, version) else {
            return Ok(ApprovalOpening::Reply(reply(rpc_id, None)));
        };
        if state.pending.len() >= PENDING_LIMIT {
            return Ok(ApprovalOpening::Reply(reply(rpc_id, None)));
        }
        if request.allow_once.is_some()
            && request
                .exact_action
                .as_ref()
                .is_some_and(|action| state.grants.contains(action))
        {
            let events = self
                .store
                .append_batch(
                    self.logical_session_id,
                    vec![
                        Event::PermissionRequested {
                            card: request.card.clone(),
                        },
                        Event::PermissionResolved {
                            decision_id: request.card.decision_id,
                            decision: PermissionDecision::Approve,
                        },
                    ],
                )
                .await?;
            state.resolved.push_back(request.card.decision_id);
            while state.resolved.len() > RESOLVED_LIMIT {
                state.resolved.pop_front();
            }
            for event in events {
                let _ = self.notifications.send(event);
            }
            return Ok(ApprovalOpening::Reply(reply(
                rpc_id,
                request.allow_once.as_deref(),
            )));
        }
        let event = self
            .store
            .append(
                self.logical_session_id,
                Event::PermissionRequested {
                    card: request.card.clone(),
                },
            )
            .await?;
        let decision_id = request.card.decision_id;
        let (sender, response) = oneshot::channel();
        state.pending.insert(
            decision_id,
            PendingDecision {
                rpc_id: request.rpc_id,
                card: request.card,
                allow_once: request.allow_once,
                reject_once: request.reject_once,
                exact_action: request.exact_action,
                response: sender,
            },
        );
        let _ = self.notifications.send(event);
        Ok(ApprovalOpening::Pending {
            decision_id,
            response,
        })
    }

    pub(crate) async fn cancel_pending(&self) -> anyhow::Result<()> {
        let ids = {
            let state = self.state.lock().await;
            state.pending.keys().copied().collect::<Vec<_>>()
        };
        let mut result = Ok(());
        for id in ids {
            if let Err(error) = self.resolve(id, PermissionDecision::Cancel).await {
                if result.is_ok() {
                    result = Err(error);
                }
            }
        }
        let mut state = self.state.lock().await;
        state.pending.clear();
        result
    }

    pub(crate) async fn cancel_rpc_request(&self, rpc_id: &Value) -> anyhow::Result<()> {
        let id = {
            let state = self.state.lock().await;
            state
                .pending
                .iter()
                .find(|(_, pending)| pending.rpc_id == *rpc_id)
                .map(|(id, _)| *id)
        };
        if let Some(id) = id {
            self.resolve(id, PermissionDecision::Cancel).await?;
        }
        Ok(())
    }
}
