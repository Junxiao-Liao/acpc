use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex as StdMutex};

use acpc_protocol::negotiation::{Capabilities, Version};
use acpc_protocol::orchestration::{
    AssignmentLifecycle, DelegatedTask, DelegationOperation, ReviewResponse, SubagentDescriptor,
    SubagentOutcome, SubagentReview,
};
use serde_json::{Value, json};
use tokio::sync::{Mutex, Notify, oneshot};
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::approvals::elicitation_form::ValidatedForm;
use crate::approvals::elicitation_request::decision_reply;
use crate::approvals::permission_request::reply as permission_reply;
use crate::approvals::review_routing::{
    DecisionReviewRouter, ReviewCancelFuture, ReviewOpenFuture, RoutedFormReview,
    RoutedPermissionReview,
};
use crate::local_events::LocalEventStore;
use crate::orchestration::ipc_bridge::{IpcEndpoint, start_listener};
use crate::orchestration::ipc_shim::{PreparedShim, fallback_command, prepare_shim};
use crate::orchestration::mcp_bridge::start_http;
use crate::orchestration::operations;
use crate::orchestration::policy::{DelegationChannel, OrchestrationTier, role_prompt};
use crate::orchestration::projection::ProjectionSender;
use crate::registry::{ActiveOrchestration, DelegationPolicy, Registry};

mod policy_reviews;
mod review_router;
mod subagent;

pub(crate) use subagent::delegation_bootstrap;
use subagent::{http_server_config, stdio_server_config};

pub(crate) const MAX_CHILDREN: usize = 8;
pub(crate) const MAX_MAILBOX_RESULTS: usize = 16;

#[derive(Clone)]
pub(crate) struct RuntimeOrchestration {
    pub registry: Registry,
    pub store: LocalEventStore,
    pub local_cwd: PathBuf,
    pub logical_session_id: String,
    pub active: ActiveOrchestration,
    pub delegation_timeout_secs: u64,
    pub approval_mode: Option<String>,
    pub root_scope: String,
}

#[derive(Clone)]
pub(crate) struct ActiveContext {
    pub config: RuntimeOrchestration,
    pub sender: ProjectionSender,
    pub scope: String,
    pub tier: OrchestrationTier,
    pub generation: Uuid,
}

#[derive(Clone)]
pub(crate) struct AssignmentLaunch {
    pub harness_id: String,
    pub model_id: Option<String>,
    pub effort: Option<String>,
    pub tier: OrchestrationTier,
}

#[derive(Clone)]
pub enum WorkerInvocation {
    Delegate {
        tasks: Vec<DelegatedTask>,
    },
    ResolveReview {
        ticket: String,
        response: ReviewResponse,
    },
    Cancel {
        handle: String,
    },
}

impl From<DelegationOperation> for WorkerInvocation {
    fn from(operation: DelegationOperation) -> Self {
        match operation {
            DelegationOperation::Delegate { tasks } => Self::Delegate { tasks },
            DelegationOperation::ResolveReview { ticket, response } => {
                Self::ResolveReview { ticket, response }
            }
            DelegationOperation::Cancel { handle } => Self::Cancel { handle },
        }
    }
}

pub(crate) enum ReviewExpectation {
    Permission {
        allow_once: Option<String>,
        reject_once: Option<String>,
    },
    Form {
        schema: ValidatedForm,
    },
}

pub(crate) enum ReviewReopen {
    Permission { params: Value, version: Version },
    Form { params: Value, native_id: String },
}

pub(crate) struct AssignmentReview {
    pub ticket: String,
    pub kind: acpc_protocol::orchestration::SubagentReviewKind,
    pub actor: String,
    pub title: String,
    pub detail: String,
    pub revision: u64,
    pub rpc_id: Value,
    pub scope: Uuid,
    pub origin_handle: String,
    pub origin_worker: String,
    pub expectation: ReviewExpectation,
    pub reopen: ReviewReopen,
    pub response: oneshot::Sender<Value>,
}

impl ReviewExpectation {
    pub(crate) fn allowed_decisions(&self) -> Vec<&'static str> {
        let mut allowed = Vec::new();
        match self {
            Self::Permission { allow_once, .. } => {
                if allow_once.is_some() {
                    allowed.push("allow_once");
                }
                allowed.push("deny");
            }
            Self::Form { .. } => {
                allowed.push("answer");
                allowed.push("deny");
            }
        }
        allowed.push("escalate");
        allowed.push("cancel");
        allowed
    }
}

impl AssignmentReview {
    pub fn view(&self) -> SubagentReview {
        let answer_schema = match &self.expectation {
            ReviewExpectation::Form { schema } => Some(schema.schema.clone()),
            _ => None,
        };
        let allowed_decisions = self
            .expectation
            .allowed_decisions()
            .into_iter()
            .map(str::to_owned)
            .collect();
        SubagentReview {
            ticket: self.ticket.clone(),
            handle: self.origin_handle.clone(),
            label: self.origin_worker.clone(),
            kind: self.kind,
            actor: self.actor.clone(),
            title: self.title.clone(),
            detail: self.detail.clone(),
            revision: self.revision,
            allowed_decisions,
            answer_schema,
        }
    }
}

pub(crate) struct AssignmentEntry {
    pub handle: String,
    pub worker: String,
    pub parent_scope: String,
    pub generation: Uuid,
    pub state: AssignmentLifecycle,
    pub cancellation: tokio_util::sync::CancellationToken,
    pub outcome: Option<SubagentOutcome>,
    pub outcome_consumed: bool,
    pub reviews: BTreeMap<String, AssignmentReview>,
}

impl AssignmentEntry {
    pub fn live(&self) -> bool {
        !matches!(
            self.state,
            AssignmentLifecycle::Done
                | AssignmentLifecycle::Failed
                | AssignmentLifecycle::Cancelled
        )
    }

    pub fn descriptor(&self) -> SubagentDescriptor {
        SubagentDescriptor {
            handle: self.handle.clone(),
            label: self.worker.clone(),
            state: self.state,
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct JoinSnapshot {
    pub results: Vec<SubagentOutcome>,
    pub reviews: Vec<SubagentReview>,
    pub live: Vec<SubagentDescriptor>,
}

impl JoinSnapshot {
    pub fn empty(&self) -> bool {
        self.results.is_empty() && self.reviews.is_empty() && self.live.is_empty()
    }
}

#[derive(Clone, Default)]
pub(crate) struct JoinState {
    pub outcomes: usize,
    pub reviews: usize,
    pub review_revisions: BTreeMap<String, u64>,
    pub live: usize,
}

pub(crate) struct ControlState {
    pub active: Option<ActiveContext>,
    pub assignments: BTreeMap<String, AssignmentEntry>,
    pub next_spawn_seq: u64,
    pub shutting_down: bool,
    pub policy_watcher_epoch: u64,
}

pub(crate) struct ControlShared {
    pub token: String,
    pub state: Mutex<ControlState>,
    pub state_changed: Notify,
    endpoint: StdMutex<IpcEndpoint>,
    parent: StdMutex<Option<ParentLink>>,
}

#[derive(Clone)]
pub(crate) struct ParentLink {
    pub control: Arc<ControlShared>,
    pub assignment_handle: String,
}

#[derive(Clone)]
pub(crate) struct ParentReviewRouter {
    pub shared: Arc<ControlShared>,
    pub assignment_handle: String,
    pub parent_scope: String,
    pub generation: Uuid,
    pub worker: String,
}

impl ControlShared {
    pub fn invoke(
        self: &Arc<Self>,
        invocation: WorkerInvocation,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, String>> + Send>> {
        let shared = Arc::clone(self);
        Box::pin(async move {
            let operation = match &invocation {
                WorkerInvocation::Delegate { .. } => "delegate",
                WorkerInvocation::ResolveReview { .. } => "resolve_subagent_review",
                WorkerInvocation::Cancel { .. } => "cancel_subagent",
            };
            crate::diagnostics::log(
                crate::diagnostics::LogLevel::Info,
                "orchestration",
                "subagent_invoke",
                format!("subagent operation {operation} invoked"),
                crate::diagnostics::LogFields::new()
                    .details(serde_json::json!({"operation": operation})),
            );
            let active = {
                let state = shared.state.lock().await;
                state.active.clone()
            };
            let Some(active) = active else {
                return Err("subagent delegation is not active for the current turn".to_owned());
            };
            if active.tier == OrchestrationTier::Worker {
                return Err("worker tiers cannot delegate further".to_owned());
            }
            let result = match invocation {
                WorkerInvocation::Delegate { tasks } => {
                    operations::delegate_subagents(Arc::clone(&shared), active, tasks).await
                }
                WorkerInvocation::ResolveReview { ticket, response } => {
                    operations::resolve_subagent_review(
                        Arc::clone(&shared),
                        active,
                        ticket,
                        response,
                    )
                    .await
                }
                WorkerInvocation::Cancel { handle } => {
                    operations::cancel_subagent(Arc::clone(&shared), active, handle).await
                }
            };
            if let Err(error) = result.as_ref() {
                crate::diagnostics::log(
                    crate::diagnostics::LogLevel::Warn,
                    "orchestration",
                    "subagent_rejected",
                    format!("subagent operation {operation} rejected: {error}"),
                    crate::diagnostics::LogFields::new().details(serde_json::json!({
                        "operation": operation,
                        "error": error,
                    })),
                );
            }
            result
        })
    }

    pub fn endpoint(&self) -> IpcEndpoint {
        match self.endpoint.lock() {
            Ok(endpoint) => endpoint.clone(),
            Err(_) => IpcEndpoint::new(),
        }
    }

    fn set_endpoint(&self, endpoint: IpcEndpoint) {
        if let Ok(mut current) = self.endpoint.lock() {
            *current = endpoint;
        }
    }

    pub(crate) fn set_parent(&self, parent: ParentLink) {
        if let Ok(mut current) = self.parent.lock() {
            *current = Some(parent);
        }
    }

    pub(crate) fn parent(&self) -> Option<ParentLink> {
        self.parent.lock().ok().and_then(|parent| parent.clone())
    }

    pub(crate) fn notify_changed(&self) {
        self.state_changed.notify_waiters();
    }

    pub(crate) async fn finish_assignment(&self, handle: &str, outcome: SubagentOutcome) {
        let mut state = self.state.lock().await;
        if let Some(entry) = state.assignments.get_mut(handle)
            && entry.outcome.is_none()
        {
            entry.reviews.clear();
            entry.state = match outcome.status {
                acpc_protocol::orchestration::AssignmentOutcomeStatus::Done => {
                    AssignmentLifecycle::Done
                }
                acpc_protocol::orchestration::AssignmentOutcomeStatus::Failed => {
                    AssignmentLifecycle::Failed
                }
                acpc_protocol::orchestration::AssignmentOutcomeStatus::Cancelled => {
                    AssignmentLifecycle::Cancelled
                }
            };
            entry.outcome = Some(outcome);
        }
        drop(state);
        self.notify_changed();
    }

    pub(crate) async fn set_assignment_state(&self, handle: &str, lifecycle: AssignmentLifecycle) {
        let changed = {
            let mut state = self.state.lock().await;
            if let Some(entry) = state.assignments.get_mut(handle)
                && entry.live()
            {
                entry.state = lifecycle;
                true
            } else {
                false
            }
        };
        if changed {
            self.notify_changed();
        }
    }

    pub(crate) async fn peek_join_state(&self, scope: &str, generation: Uuid) -> Option<JoinState> {
        let state = self.state.lock().await;
        let mut result = JoinState::default();
        for entry in state.assignments.values() {
            if entry.parent_scope != scope || entry.generation != generation {
                continue;
            }
            if entry.live() {
                result.live += 1;
            }
            result.reviews += entry.reviews.len();
            result.review_revisions.extend(
                entry
                    .reviews
                    .values()
                    .map(|review| (review.ticket.clone(), review.revision)),
            );
            if !entry.outcome_consumed && entry.outcome.is_some() {
                result.outcomes += 1;
            }
        }
        if result.live == 0 && result.reviews == 0 && result.outcomes == 0 {
            return None;
        }
        Some(result)
    }

    pub(crate) async fn take_join_snapshot(&self, scope: &str, generation: Uuid) -> JoinSnapshot {
        let mut state = self.state.lock().await;
        let store = state
            .active
            .as_ref()
            .map(|active| active.config.store.clone());
        let mut consumed = Vec::new();
        let mut snapshot = JoinSnapshot::default();
        for entry in state.assignments.values_mut() {
            if entry.parent_scope != scope || entry.generation != generation {
                continue;
            }
            if entry.live() {
                snapshot.live.push(entry.descriptor());
            }
            if !entry.outcome_consumed
                && let Some(outcome) = entry.outcome.clone()
            {
                entry.outcome_consumed = true;
                consumed.push(entry.handle.clone());
                snapshot.results.push(outcome);
            }
            snapshot
                .reviews
                .extend(entry.reviews.values().map(AssignmentReview::view));
        }
        drop(state);
        if let Some(store) = store
            && !consumed.is_empty()
            && let Err(error) = store.mark_subagent_outcomes_consumed(&consumed).await
        {
            crate::diagnostics::log_error(
                "orchestration",
                "subagent_outcome_consumed_persist_failed",
                "subagent outcome consumption could not be persisted".to_owned(),
                crate::diagnostics::LogFields::new().details(serde_json::json!({
                    "error": format!("{error:#}"),
                    "handles": consumed,
                })),
            );
        }
        snapshot
    }
}

struct ControlOwner {
    shared: Arc<ControlShared>,
    tasks: StdMutex<Vec<JoinHandle<()>>>,
    shim: StdMutex<Option<Option<PreparedShim>>>,
}

impl Drop for ControlOwner {
    fn drop(&mut self) {
        if let Ok(mut tasks) = self.tasks.lock() {
            for task in tasks.drain(..) {
                task.abort();
            }
        }
        self.shared.endpoint().cleanup();
        if let Ok(shim) = self.shim.lock()
            && let Some(Some(shim)) = shim.as_ref()
        {
            let _ = std::fs::remove_dir_all(&shim.directory);
        }
    }
}

#[derive(Clone)]
pub(crate) struct SubagentControl {
    owner: Arc<ControlOwner>,
}

pub struct SessionDelegation {
    pub(crate) control: SubagentControl,
    pub(crate) tier: OrchestrationTier,
    pub(crate) channel: DelegationChannel,
    pub(crate) bootstrap_pending: bool,
    pub(crate) instructions: String,
    pub(crate) delegation_policy: DelegationPolicy,
    pub(crate) system_prompt: Option<String>,
    pub(crate) mcp_servers: Vec<Value>,
}

impl SessionDelegation {
    pub(crate) fn control(&self) -> SubagentControl {
        self.control.clone()
    }
}

pub(crate) async fn configure_session_delegation(
    control: SubagentControl,
    capabilities: Capabilities,
    version: Version,
    active: &ActiveOrchestration,
    tier: OrchestrationTier,
) -> anyhow::Result<SessionDelegation> {
    let mut channel = DelegationChannel::Fallback;
    let mut servers = Vec::new();
    let delegates = tier != OrchestrationTier::Worker;
    if delegates
        && capabilities.mcp_http
        && let Ok(url) = control.start_mcp_http().await
    {
        servers.push(http_server_config(&url, control.token()));
        channel = DelegationChannel::Mcp;
    } else if delegates
        && capabilities.mcp_stdio
        && control.start_ipc().await.is_ok()
        && let Some(config) = stdio_server_config(version, &control)
    {
        servers.push(config);
        channel = DelegationChannel::Mcp;
    } else if delegates && control.start_ipc().await.is_ok() {
        channel = DelegationChannel::Ipc;
    }
    let command = if channel == DelegationChannel::Ipc {
        control.command_hint()
    } else {
        String::new()
    };
    let instructions = role_prompt(tier, active, channel, &command)?;
    let prompt = capabilities.system_prompt.then(|| instructions.clone());
    let bootstrap_pending = prompt.is_none();
    Ok(SessionDelegation {
        control,
        tier,
        channel,
        bootstrap_pending,
        instructions,
        delegation_policy: active.delegation_policy,
        system_prompt: prompt,
        mcp_servers: servers,
    })
}
