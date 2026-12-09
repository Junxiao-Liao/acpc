use std::collections::{BTreeMap, HashSet, VecDeque};
use std::sync::Arc;

use acpc_protocol::approvals::{DecisionAcknowledgment, PermissionCard, PermissionDecision};
use acpc_protocol::elicitation::{ElicitationCard, FormDecision, FormOutcome};
use acpc_protocol::events::{Event, SessionEvent};
use serde::Serialize;
use serde_json::Value;
use tokio::sync::{Mutex, broadcast, oneshot};
use uuid::Uuid;

use crate::approvals::elicitation_form::{FormView, ValidatedForm};
use crate::approvals::elicitation_request::{
    cancel_reply, decision_reply, invalid_params, parse_form,
};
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
    forms: BTreeMap<Uuid, PendingForm>,
    resolved: VecDeque<Uuid>,
    grants: HashSet<[u8; 32]>,
    next_sequence: u64,
}

struct PendingDecision {
    rpc_id: Value,
    card: PermissionCard,
    allow_once: Option<String>,
    reject_once: Option<String>,
    exact_action: Option<[u8; 32]>,
    response: oneshot::Sender<Value>,
    sequence: u64,
}

struct PendingForm {
    rpc_id: Value,
    card: ElicitationCard,
    schema: ValidatedForm,
    response: oneshot::Sender<Value>,
    sequence: u64,
}

#[derive(Clone, Serialize)]
#[serde(tag = "type", content = "card", rename_all = "snake_case")]
pub enum BrokerCard {
    Permission(PermissionCard),
    Form(FormView),
}

impl BrokerCard {
    pub fn decision_id(&self) -> Uuid {
        match self {
            Self::Permission(card) => card.decision_id,
            Self::Form(view) => view.card.decision_id,
        }
    }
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
                forms: BTreeMap::new(),
                resolved: VecDeque::new(),
                grants: HashSet::new(),
                next_sequence: 0,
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

    pub async fn forms(&self) -> Vec<FormView> {
        self.state
            .lock()
            .await
            .forms
            .values()
            .map(|pending| pending.schema.view(pending.card.clone()))
            .collect()
    }

    pub async fn form(&self, id: Uuid) -> Option<FormView> {
        self.state
            .lock()
            .await
            .forms
            .get(&id)
            .map(|pending| pending.schema.view(pending.card.clone()))
    }

    pub async fn cards(&self) -> Vec<BrokerCard> {
        let state = self.state.lock().await;
        let mut cards = state
            .pending
            .values()
            .map(|pending| {
                (
                    pending.sequence,
                    BrokerCard::Permission(pending.card.clone()),
                )
            })
            .chain(state.forms.values().map(|pending| {
                (
                    pending.sequence,
                    BrokerCard::Form(pending.schema.view(pending.card.clone())),
                )
            }))
            .collect::<Vec<_>>();
        cards.sort_by_key(|(sequence, _)| *sequence);
        cards.into_iter().map(|(_, card)| card).collect()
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
        push_resolved(&mut state, id);
        let _ = self.notifications.send(event);
        let _ = pending
            .response
            .send(reply(pending.rpc_id, option.as_deref()));
        Ok(DecisionAcknowledgment::Resolved)
    }

    pub async fn resolve_form(
        &self,
        id: Uuid,
        decision: FormDecision,
    ) -> anyhow::Result<DecisionAcknowledgment> {
        let mut state = self.state.lock().await;
        if state.resolved.contains(&id) {
            return Ok(DecisionAcknowledgment::AlreadyResolved);
        }
        let Some(pending) = state.forms.get(&id) else {
            return Ok(DecisionAcknowledgment::Unknown);
        };
        let (outcome, action, content) = match decision {
            FormDecision::Accept { content } => {
                if !pending.schema.valid_content(&content) {
                    return Ok(DecisionAcknowledgment::Invalid);
                }
                (FormOutcome::Accepted, "accept", Some(content))
            }
            FormDecision::Decline => (FormOutcome::Declined, "decline", None),
            FormDecision::Cancel => (FormOutcome::Cancelled, "cancel", None),
        };
        let event = self
            .store
            .append(
                self.logical_session_id,
                Event::ElicitationResolved {
                    decision_id: id,
                    outcome,
                },
            )
            .await?;
        let Some(pending) = state.forms.remove(&id) else {
            return Ok(DecisionAcknowledgment::AlreadyResolved);
        };
        push_resolved(&mut state, id);
        let _ = self.notifications.send(event);
        let _ = pending
            .response
            .send(decision_reply(pending.rpc_id, action, content));
        Ok(DecisionAcknowledgment::Resolved)
    }

    pub(crate) async fn open_request(
        &self,
        rpc_id: Value,
        params: &Value,
        version: acpc_protocol::negotiation::Version,
    ) -> anyhow::Result<ApprovalOpening> {
        let mut state = self.state.lock().await;
        if duplicate_rpc(&state, &rpc_id) {
            return Ok(ApprovalOpening::Ignored);
        }
        let Some(request) = parse_request(rpc_id.clone(), params, version) else {
            return Ok(ApprovalOpening::Reply(reply(rpc_id, None)));
        };
        if pending_count(&state) >= PENDING_LIMIT {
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
            push_resolved(&mut state, request.card.decision_id);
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
        let sequence = next_sequence(&mut state);
        state.pending.insert(
            decision_id,
            PendingDecision {
                rpc_id: request.rpc_id,
                card: request.card,
                allow_once: request.allow_once,
                reject_once: request.reject_once,
                exact_action: request.exact_action,
                response: sender,
                sequence,
            },
        );
        let _ = self.notifications.send(event);
        Ok(ApprovalOpening::Pending {
            decision_id,
            response,
        })
    }

    pub(crate) async fn open_form(
        &self,
        rpc_id: Value,
        params: &Value,
        native_id: &str,
    ) -> anyhow::Result<ApprovalOpening> {
        let mut state = self.state.lock().await;
        if duplicate_rpc(&state, &rpc_id) {
            return Ok(ApprovalOpening::Ignored);
        }
        let Ok(schema) = parse_form(params, native_id) else {
            return Ok(ApprovalOpening::Reply(invalid_params(rpc_id)));
        };
        if pending_count(&state) >= PENDING_LIMIT {
            return Ok(ApprovalOpening::Reply(cancel_reply(rpc_id)));
        }
        let card = ElicitationCard {
            decision_id: Uuid::new_v4(),
            message: schema.message.clone(),
        };
        let event = self
            .store
            .append(
                self.logical_session_id,
                Event::ElicitationRequested { card: card.clone() },
            )
            .await?;
        let decision_id = card.decision_id;
        let (sender, response) = oneshot::channel();
        let sequence = next_sequence(&mut state);
        state.forms.insert(
            decision_id,
            PendingForm {
                rpc_id,
                card,
                schema,
                response: sender,
                sequence,
            },
        );
        let _ = self.notifications.send(event);
        Ok(ApprovalOpening::Pending {
            decision_id,
            response,
        })
    }

    pub(crate) async fn cancel_decision(&self, id: Uuid) -> anyhow::Result<()> {
        let form = self.state.lock().await.forms.contains_key(&id);
        if form {
            self.resolve_form(id, FormDecision::Cancel).await?;
        } else {
            self.resolve(id, PermissionDecision::Cancel).await?;
        }
        Ok(())
    }

    pub(crate) async fn cancel_pending(&self) -> anyhow::Result<()> {
        let (permissions, forms) = {
            let state = self.state.lock().await;
            (
                state.pending.keys().copied().collect::<Vec<_>>(),
                state.forms.keys().copied().collect::<Vec<_>>(),
            )
        };
        let mut result = Ok(());
        for id in permissions {
            if let Err(error) = self.resolve(id, PermissionDecision::Cancel).await
                && result.is_ok()
            {
                result = Err(error);
            }
        }
        for id in forms {
            if let Err(error) = self.resolve_form(id, FormDecision::Cancel).await
                && result.is_ok()
            {
                result = Err(error);
            }
        }
        let mut state = self.state.lock().await;
        state.pending.clear();
        state.forms.clear();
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
                .or_else(|| {
                    state
                        .forms
                        .iter()
                        .find(|(_, pending)| pending.rpc_id == *rpc_id)
                        .map(|(id, _)| *id)
                })
        };
        if let Some(id) = id {
            self.cancel_decision(id).await?;
        }
        Ok(())
    }
}

fn duplicate_rpc(state: &DecisionState, rpc_id: &Value) -> bool {
    state
        .pending
        .values()
        .any(|pending| pending.rpc_id == *rpc_id)
        || state
            .forms
            .values()
            .any(|pending| pending.rpc_id == *rpc_id)
}

fn pending_count(state: &DecisionState) -> usize {
    state.pending.len() + state.forms.len()
}

fn push_resolved(state: &mut DecisionState, id: Uuid) {
    state.resolved.push_back(id);
    while state.resolved.len() > RESOLVED_LIMIT {
        state.resolved.pop_front();
    }
}

fn next_sequence(state: &mut DecisionState) -> u64 {
    let sequence = state.next_sequence;
    state.next_sequence = state.next_sequence.wrapping_add(1);
    sequence
}
