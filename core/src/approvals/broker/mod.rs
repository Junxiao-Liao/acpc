use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::Arc;

use acpc_protocol::approval_mode::ApprovalPolicy;
use acpc_protocol::approvals::{DecisionAcknowledgment, PermissionCard, PermissionDecision};
use acpc_protocol::elicitation::{FormDecision, FormOutcome};
use acpc_protocol::events::{Event, SessionEvent};
use rust_i18n::t;
use serde_json::Value;
use tokio::sync::{Mutex, broadcast};
use uuid::Uuid;

use super::strings::{LEAD_ACTOR, UNREPRESENTABLE_REQUEST};
pub(crate) use crate::approvals::broker_state::{ApprovalOpening, BrokerCard};
use crate::approvals::broker_state::{
    DecisionState, PendingDecision, ReroutedDecision, policy_allows, policy_strictness,
    push_resolved,
};
use crate::approvals::elicitation_form::FormView;
use crate::approvals::elicitation_request::decision_reply;
use crate::approvals::permission_request::reply;
use crate::approvals::review_routing::{DecisionReviewRouter, RoutedPermissionReview};
use crate::local_events::LocalEventStore;

mod cancel;
mod resolve;

#[derive(Clone)]
pub struct DecisionBroker {
    pub(crate) store: LocalEventStore,
    pub(crate) logical_session_id: Uuid,
    pub(crate) scope: Uuid,
    pub(crate) origin: Option<String>,
    pub(crate) research_run: Option<Uuid>,
    pub(crate) review_router: Option<Arc<dyn DecisionReviewRouter>>,
    pub(crate) state: Arc<Mutex<DecisionState>>,
    pub(crate) requests_being_announced: tokio::sync::watch::Sender<usize>,
    pub(crate) notifications: broadcast::Sender<SessionEvent>,
    pub(crate) policy_watch: tokio::sync::watch::Sender<ApprovalPolicy>,
    pub(crate) posture: Option<crate::approvals::posture::HeadlessPosture>,
    pub(crate) native_auto: Arc<std::sync::Mutex<HashMap<Uuid, bool>>>,
}

pub(super) struct RequestAnnouncement {
    being_announced: tokio::sync::watch::Sender<usize>,
}

impl RequestAnnouncement {
    fn begin(being_announced: tokio::sync::watch::Sender<usize>) -> Self {
        being_announced.send_modify(|count| *count += 1);
        Self { being_announced }
    }
}

impl Drop for RequestAnnouncement {
    fn drop(&mut self) {
        self.being_announced.send_modify(|count| *count -= 1);
    }
}

impl DecisionBroker {
    pub fn new(store: LocalEventStore, session_id: Uuid) -> Self {
        Self::with_policy(store, session_id, ApprovalPolicy::Manual)
    }

    pub(crate) fn with_policy(
        store: LocalEventStore,
        session_id: Uuid,
        policy: ApprovalPolicy,
    ) -> Self {
        let (notifications, _) = broadcast::channel(64);
        Self {
            store,
            logical_session_id: session_id,
            scope: session_id,
            origin: None,
            research_run: None,
            review_router: None,
            state: Arc::new(Mutex::new(DecisionState {
                pending: BTreeMap::new(),
                forms: BTreeMap::new(),
                resolved: VecDeque::new(),
                resolving: HashSet::new(),
                rerouted: BTreeMap::new(),
                opening_rpc: HashSet::new(),
                grants: HashSet::new(),
                policy,
                chosen_policy: policy,
                next_sequence: 0,
            })),
            requests_being_announced: tokio::sync::watch::Sender::new(0),
            notifications,
            policy_watch: tokio::sync::watch::Sender::new(policy),
            posture: None,
            native_auto: Arc::new(std::sync::Mutex::new(HashMap::new())),
        }
    }

    pub fn with_posture(mut self, posture: crate::approvals::posture::HeadlessPosture) -> Self {
        self.posture = Some(posture);
        self
    }

    pub fn subscribe_policy(&self) -> tokio::sync::watch::Receiver<ApprovalPolicy> {
        self.policy_watch.subscribe()
    }

    pub(crate) fn scoped(&self, scope: Uuid) -> Self {
        Self {
            scope,
            ..self.clone()
        }
    }

    pub(crate) fn scoped_with_origin(&self, scope: Uuid, origin: impl Into<String>) -> Self {
        let scoped = self.scoped(scope);
        Self {
            origin: Some(origin.into()),
            ..scoped
        }
    }

    pub(crate) fn for_research(self, run: Uuid) -> Self {
        let research_run = self.posture.is_none().then_some(run);
        Self {
            research_run,
            ..self
        }
    }

    pub(crate) fn with_review_router(mut self, router: Arc<dyn DecisionReviewRouter>) -> Self {
        self.review_router = Some(router);
        self
    }

    pub(crate) async fn forget_closed_worker(&self, scope: Uuid) {
        self.state
            .lock()
            .await
            .grants
            .retain(|(granted, _)| *granted != scope);
        if let Ok(mut values) = self.native_auto.lock() {
            values.remove(&scope);
        }
    }

    pub(crate) fn set_native_auto(&self, native_auto: bool) {
        if let Ok(mut values) = self.native_auto.lock() {
            values.insert(self.scope, native_auto);
        }
    }

    pub(crate) fn native_auto(&self) -> bool {
        self.native_auto
            .lock()
            .ok()
            .and_then(|values| values.get(&self.scope).copied())
            .unwrap_or(false)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<SessionEvent> {
        self.notifications.subscribe()
    }

    pub async fn policy(&self) -> ApprovalPolicy {
        self.state.lock().await.policy
    }

    pub async fn set_policy(&self, policy: ApprovalPolicy) {
        self.state.lock().await.chosen_policy = policy;
        self.apply_policy(policy).await;
    }

    pub async fn follow_harness_policy(&self, policy: ApprovalPolicy) {
        let chosen = self.state.lock().await.chosen_policy;
        self.apply_policy(policy.min(chosen)).await;
    }

    async fn apply_policy(&self, policy: ApprovalPolicy) {
        let auto_ids: Vec<Uuid> = {
            let mut state = self.state.lock().await;
            let previous = state.policy;
            state.policy = policy;
            if policy_strictness(policy) < policy_strictness(previous) {
                state.grants.clear();
            }
            state
                .pending
                .iter()
                .filter(|(_, p)| {
                    p.allow_once.is_some() && policy_allows(policy, p.workspace_edit, p.native_auto)
                })
                .map(|(id, _)| *id)
                .collect()
        };
        for id in auto_ids {
            let _ = self
                .resolve_without_user(id, PermissionDecision::Approve)
                .await;
        }
        if policy == ApprovalPolicy::Auto {
            self.reroute_pending_to_parents().await;
        }
        self.policy_watch.send_replace(policy);
    }

    async fn reroute_pending_to_parents(&self) {
        let candidates = {
            let mut state = self.state.lock().await;
            state
                .rerouted
                .retain(|_, rerouted| !rerouted.task.is_finished());
            let ids = state
                .pending
                .iter()
                .filter(|(id, pending)| pending.router.is_some() && !state.resolving.contains(id))
                .map(|(id, _)| *id)
                .collect::<Vec<_>>();
            for id in &ids {
                state.resolving.insert(*id);
            }
            ids
        };
        for decision_id in candidates {
            let event = self
                .store
                .append(
                    self.logical_session_id,
                    Event::PermissionWithdrawn { decision_id },
                )
                .await;
            let Ok(event) = event else {
                self.state.lock().await.resolving.remove(&decision_id);
                continue;
            };
            let _ = self.notifications.send(event);
            let pending = {
                let mut state = self.state.lock().await;
                state.resolving.remove(&decision_id);
                state.pending.remove(&decision_id)
            };
            let Some(pending) = pending else {
                continue;
            };
            let Some(router) = pending.router.clone() else {
                continue;
            };
            let actor = pending.card.origin.clone().unwrap_or_else(|| {
                if pending.scope == self.logical_session_id {
                    t!(LEAD_ACTOR).to_string()
                } else {
                    pending.scope.to_string()
                }
            });
            let cancel_reply = reply(&pending.rpc_id, None);
            let routed = RoutedPermissionReview {
                rpc_id: pending.rpc_id.clone(),
                scope: pending.scope,
                actor,
                title: pending.card.title.clone(),
                detail: bounded_detail(&pending.params),
                allow_once: pending.allow_once.clone(),
                reject_once: pending.reject_once.clone(),
                params: pending.params.clone(),
                version: pending.version,
            };
            match router.open_permission_review(routed).await {
                Ok(receiver) => {
                    let sender = pending.response;
                    let cancellation = tokio_util::sync::CancellationToken::new();
                    let task_cancellation = cancellation.clone();
                    let task_cancel_reply = cancel_reply.clone();
                    let task = tokio::spawn(async move {
                        tokio::select! {
                            biased;
                            _ = task_cancellation.cancelled() => {
                                let _ = sender.send(task_cancel_reply);
                            }
                            value = receiver => {
                                let _ = sender.send(value.unwrap_or(cancel_reply));
                            }
                        }
                    });
                    self.state.lock().await.rerouted.insert(
                        decision_id,
                        ReroutedDecision {
                            scope: pending.scope,
                            cancellation,
                            task,
                        },
                    );
                }
                Err(_) => {
                    let _ = pending.response.send(cancel_reply);
                }
            }
        }
    }

    pub(super) async fn wait_until_announced_requests_can_be_answered(&self) {
        let mut being_announced = self.requests_being_announced.subscribe();
        tokio::select! {
            _ = being_announced.wait_for(|count| *count == 0) => {}
            () = self.store.wait_for_storage_problem() => {}
        }
    }

    pub(super) fn announce_request(&self) -> RequestAnnouncement {
        RequestAnnouncement::begin(self.requests_being_announced.clone())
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
        self.wait_until_announced_requests_can_be_answered().await;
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
}

pub(crate) fn bounded_detail(value: &Value) -> String {
    let encoded =
        serde_json::to_string(value).unwrap_or_else(|_| t!(UNREPRESENTABLE_REQUEST).to_string());
    bounded_text(&encoded, 2048)
}

pub(crate) fn bounded_text(text: &str, limit: usize) -> String {
    let mut bounded = text.chars().take(limit).collect::<String>();
    if text.chars().count() > limit {
        bounded.push('…');
    }
    bounded
}
