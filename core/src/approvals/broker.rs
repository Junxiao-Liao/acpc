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
    DecisionState, GRANT_LIMIT, ReroutedDecision, policy_allows, policy_strictness, push_resolved,
};
use crate::approvals::elicitation_form::FormView;
use crate::approvals::elicitation_request::decision_reply;
use crate::approvals::permission_request::reply;
use crate::approvals::review_routing::{DecisionReviewRouter, RoutedPermissionReview};
use crate::local_events::LocalEventStore;

#[derive(Clone)]
pub struct DecisionBroker {
    pub(crate) store: LocalEventStore,
    pub(crate) logical_session_id: Uuid,
    pub(crate) scope: Uuid,
    pub(crate) origin: Option<String>,
    pub(crate) review_router: Option<Arc<dyn DecisionReviewRouter>>,
    pub(crate) state: Arc<Mutex<DecisionState>>,
    pub(crate) notifications: broadcast::Sender<SessionEvent>,
    pub(crate) policy_watch: tokio::sync::watch::Sender<ApprovalPolicy>,
    pub(crate) posture: Option<crate::approvals::posture::HeadlessPosture>,
    pub(crate) native_auto: Arc<std::sync::Mutex<HashMap<Uuid, bool>>>,
}

impl DecisionBroker {
    pub fn new(store: LocalEventStore, session_id: Uuid) -> Self {
        let (notifications, _) = broadcast::channel(64);
        Self {
            store,
            logical_session_id: session_id,
            scope: session_id,
            origin: None,
            review_router: None,
            state: Arc::new(Mutex::new(DecisionState {
                pending: BTreeMap::new(),
                forms: BTreeMap::new(),
                resolved: VecDeque::new(),
                resolving: HashSet::new(),
                rerouted: BTreeMap::new(),
                opening_rpc: HashSet::new(),
                grants: HashSet::new(),
                policy: ApprovalPolicy::Manual,
                next_sequence: 0,
            })),
            notifications,
            policy_watch: tokio::sync::watch::Sender::new(ApprovalPolicy::Manual),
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

    pub(crate) fn with_review_router(mut self, router: Arc<dyn DecisionReviewRouter>) -> Self {
        self.review_router = Some(router);
        self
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
            let _ = self.resolve(id, PermissionDecision::Approve).await;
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
            let event = match event {
                Ok(event) => event,
                Err(_) => {
                    self.state.lock().await.resolving.remove(&decision_id);
                    continue;
                }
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
            let cancel_reply = reply(pending.rpc_id.clone(), None);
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
        let (option, grant) = {
            let mut state = self.state.lock().await;
            if state.resolved.contains(&id) || state.resolving.contains(&id) {
                return Ok(DecisionAcknowledgment::AlreadyResolved);
            }
            let Some(pending) = state.pending.get(&id) else {
                return Ok(DecisionAcknowledgment::Unknown);
            };
            let pending_scope = pending.scope;
            let prepared = match decision {
                PermissionDecision::Approve => {
                    let option = pending
                        .allow_once
                        .clone()
                        .or_else(|| pending.allow_always.clone());
                    let Some(option) = option else {
                        return Ok(DecisionAcknowledgment::Invalid);
                    };
                    (Some(option), None)
                }
                PermissionDecision::AlwaysThisSession => {
                    let option = pending
                        .allow_always
                        .clone()
                        .or_else(|| pending.allow_once.clone());
                    let (Some(option), Some(key)) = (option, pending.grant_key.clone()) else {
                        return Ok(DecisionAcknowledgment::Invalid);
                    };
                    if state.grants.len() >= GRANT_LIMIT {
                        return Ok(DecisionAcknowledgment::Invalid);
                    }
                    (Some(option), Some((pending_scope, key)))
                }
                PermissionDecision::Deny => (pending.reject_once.clone(), None),
                PermissionDecision::Cancel => (None, None),
            };
            state.resolving.insert(id);
            prepared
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
            .await;
        let event = match event {
            Ok(event) => event,
            Err(error) => {
                self.state.lock().await.resolving.remove(&id);
                return Err(error);
            }
        };
        let mut state = self.state.lock().await;
        state.resolving.remove(&id);
        let Some(pending) = state.pending.remove(&id) else {
            return Ok(DecisionAcknowledgment::AlreadyResolved);
        };
        if let Some((scope, key)) = grant {
            state.grants.insert((scope, key));
        }
        push_resolved(&mut state, id);
        crate::diagnostics::log(
            crate::diagnostics::LogLevel::Info,
            "approvals",
            "permission_resolved",
            format!(
                "permission '{}' resolved as {:?}",
                pending.card.title, decision
            ),
            crate::diagnostics::LogFields::new().details(serde_json::json!({
                "decision_id": id.to_string(),
                "decision": format!("{decision:?}"),
                "title": pending.card.title,
                "scope": pending.scope.to_string(),
            })),
        );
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
        let (outcome, action, content, answer_notes) = {
            let mut state = self.state.lock().await;
            if state.resolved.contains(&id) || state.resolving.contains(&id) {
                return Ok(DecisionAcknowledgment::AlreadyResolved);
            }
            let Some(pending) = state.forms.get(&id) else {
                return Ok(DecisionAcknowledgment::Unknown);
            };
            let prepared = match decision {
                FormDecision::Accept { content, notes } => {
                    if !pending.schema.valid_content(&content) {
                        return Ok(DecisionAcknowledgment::Invalid);
                    }
                    (FormOutcome::Accepted, "accept", Some(content), notes)
                }
                FormDecision::Decline => (FormOutcome::Declined, "decline", None, None),
                FormDecision::Cancel => (FormOutcome::Cancelled, "cancel", None, None),
            };
            state.resolving.insert(id);
            prepared
        };
        let stored_content = content.clone();
        let answers = match (outcome, stored_content.as_ref()) {
            (FormOutcome::Accepted, Some(content)) => {
                let schema = self.state.lock().await.forms.get(&id).map(|pending| {
                    pending
                        .schema
                        .answer_summaries(content, answer_notes.as_deref())
                });
                schema.filter(|summaries| !summaries.is_empty())
            }
            _ => None,
        };
        let event = self
            .store
            .append(
                self.logical_session_id,
                Event::ElicitationResolved {
                    decision_id: id,
                    outcome,
                    answers,
                },
            )
            .await;
        let event = match event {
            Ok(event) => event,
            Err(error) => {
                self.state.lock().await.resolving.remove(&id);
                return Err(error);
            }
        };
        let mut state = self.state.lock().await;
        state.resolving.remove(&id);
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

    pub(crate) async fn clear_grants(&self) {
        self.state.lock().await.grants.clear();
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
        self.cancel_pending_matching(Some(self.scope)).await
    }

    pub(crate) async fn cancel_all_pending(&self) -> anyhow::Result<()> {
        self.cancel_pending_matching(None).await
    }

    async fn cancel_pending_matching(&self, scope: Option<Uuid>) -> anyhow::Result<()> {
        let (permissions, forms, rerouted) = {
            let mut state = self.state.lock().await;
            state
                .rerouted
                .retain(|_, rerouted| !rerouted.task.is_finished());
            let matches = |s: Uuid| scope.is_none_or(|target| s == target);
            let rerouted_ids = state
                .rerouted
                .iter()
                .filter(|(_, pending)| matches(pending.scope))
                .map(|(id, _)| *id)
                .collect::<Vec<_>>();
            let rerouted = rerouted_ids
                .into_iter()
                .filter_map(|id| state.rerouted.remove(&id))
                .collect::<Vec<_>>();
            (
                state
                    .pending
                    .iter()
                    .filter(|(_, p)| matches(p.scope))
                    .map(|(id, _)| *id)
                    .collect::<Vec<_>>(),
                state
                    .forms
                    .iter()
                    .filter(|(_, p)| matches(p.scope))
                    .map(|(id, _)| *id)
                    .collect::<Vec<_>>(),
                rerouted,
            )
        };
        for pending in &rerouted {
            pending.cancellation.cancel();
        }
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
        for pending in rerouted {
            let _ = pending.task.await;
        }
        result
    }

    pub(crate) async fn cancel_rpc_request(&self, rpc_id: &Value) -> anyhow::Result<()> {
        if let Some(router) = self.review_router.clone() {
            let _ = router.cancel_rpc_review(rpc_id).await;
        }
        let id = {
            let state = self.state.lock().await;
            state
                .pending
                .iter()
                .find(|(_, p)| p.scope == self.scope && p.rpc_id == *rpc_id)
                .map(|(id, _)| *id)
                .or_else(|| {
                    state
                        .forms
                        .iter()
                        .find(|(_, p)| p.scope == self.scope && p.rpc_id == *rpc_id)
                        .map(|(id, _)| *id)
                })
        };
        if let Some(id) = id {
            self.cancel_decision(id).await?;
        }
        Ok(())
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
