use std::collections::{BTreeMap, HashSet, VecDeque};

use acpc_protocol::approval_mode::ApprovalPolicy;
use acpc_protocol::approvals::PermissionCard;
use acpc_protocol::elicitation::ElicitationCard;
use serde::Serialize;
use serde_json::Value;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::approvals::elicitation_form::{FormView, ValidatedForm};
use crate::approvals::permission_request::SessionGrantKey;

pub(crate) const PENDING_LIMIT: usize = 1_024;
pub(crate) const RESOLVED_LIMIT: usize = 512;

pub(crate) struct DecisionState {
    pub(crate) pending: BTreeMap<Uuid, PendingDecision>,
    pub(crate) forms: BTreeMap<Uuid, PendingForm>,
    pub(crate) resolved: VecDeque<Uuid>,
    pub(crate) resolving: HashSet<Uuid>,
    pub(crate) rerouted: BTreeMap<Uuid, ReroutedDecision>,
    pub(crate) opening_rpc: HashSet<(Uuid, String)>,
    pub(crate) grants: HashSet<(Uuid, SessionGrantKey)>,
    pub(crate) policy: ApprovalPolicy,
    pub(crate) chosen_policy: ApprovalPolicy,
    pub(crate) next_sequence: u64,
}

impl DecisionState {
    pub(crate) fn add_grant(&mut self, grant: (Uuid, SessionGrantKey)) -> Vec<Uuid> {
        let also_allowed = self
            .pending
            .iter()
            .filter(|(_, pending)| {
                grant.1 == SessionGrantKey::PublicWebPages && pending.grant.as_ref() == Some(&grant)
            })
            .map(|(id, _)| *id)
            .collect();
        self.grants.insert(grant);
        also_allowed
    }
}

pub(crate) struct ReroutedDecision {
    pub(crate) scope: Uuid,
    pub(crate) cancellation: CancellationToken,
    pub(crate) task: tokio::task::JoinHandle<()>,
}

pub(crate) struct PendingDecision {
    pub(crate) scope: Uuid,
    pub(crate) rpc_id: Value,
    pub(crate) card: PermissionCard,
    pub(crate) allow_once: Option<String>,
    pub(crate) reject_once: Option<String>,
    pub(crate) allow_always: Option<String>,
    pub(crate) grant: Option<(Uuid, SessionGrantKey)>,
    pub(crate) workspace_edit: bool,
    pub(crate) native_auto: bool,
    pub(crate) response: oneshot::Sender<Value>,
    pub(crate) sequence: u64,
    pub(crate) params: Value,
    pub(crate) version: acpc_protocol::negotiation::Version,
    pub(crate) router:
        Option<std::sync::Arc<dyn crate::approvals::review_routing::DecisionReviewRouter>>,
}

pub(crate) struct PendingForm {
    pub(crate) scope: Uuid,
    pub(crate) rpc_id: Value,
    pub(crate) card: ElicitationCard,
    pub(crate) schema: ValidatedForm,
    pub(crate) response: oneshot::Sender<Value>,
    pub(crate) sequence: u64,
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
    Pending { response: oneshot::Receiver<Value> },
    NotShown { reply: Value, notice: String },
    Ignored,
}

pub(crate) fn policy_strictness(policy: ApprovalPolicy) -> u8 {
    match policy {
        ApprovalPolicy::Manual => 0,
        ApprovalPolicy::AllowEdits => 1,
        ApprovalPolicy::Auto => 2,
        ApprovalPolicy::Bypass => 3,
    }
}

pub(crate) fn policy_allows(
    policy: ApprovalPolicy,
    workspace_edit: bool,
    native_auto: bool,
) -> bool {
    policy == ApprovalPolicy::Bypass
        || (workspace_edit
            && (policy == ApprovalPolicy::AllowEdits
                || (policy == ApprovalPolicy::Auto && native_auto)))
}

pub(crate) fn duplicate_rpc(state: &DecisionState, rpc_id: &Value, scope: Uuid) -> bool {
    let matches_rpc = |s: Uuid, id: &Value| s == scope && id == rpc_id;
    state
        .pending
        .values()
        .any(|p| matches_rpc(p.scope, &p.rpc_id))
        || state
            .forms
            .values()
            .any(|p| matches_rpc(p.scope, &p.rpc_id))
}

pub(crate) fn too_many_open_questions(state: &DecisionState) -> bool {
    state.pending.len() + state.forms.len() + state.opening_rpc.len() >= PENDING_LIMIT
}

pub(crate) fn push_resolved(state: &mut DecisionState, id: Uuid) {
    state.resolved.push_back(id);
    while state.resolved.len() > RESOLVED_LIMIT {
        state.resolved.pop_front();
    }
}

pub(crate) fn next_sequence(state: &mut DecisionState) -> u64 {
    let sequence = state.next_sequence;
    state.next_sequence = state.next_sequence.wrapping_add(1);
    sequence
}
