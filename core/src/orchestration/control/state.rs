use super::{
    ActiveOrchestration, AgentSlots, Arc, AssignmentLifecycle, AssignmentReview, BTreeMap,
    CountedAgent, DelegatedTask, DelegationOperation, IpcEndpoint, JoinHandle, LocalEventStore,
    Mutex, Notify, OpenReviews, PathBuf, ProjectionSender, Registry, ReviewResponse, StdMutex,
    SubagentDescriptor, SubagentOutcome, SubagentReview, Tier, TierCandidate, Uuid,
};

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
    pub slots: AgentSlots,
}

#[derive(Clone)]
pub(crate) struct ActiveContext {
    pub config: RuntimeOrchestration,
    pub sender: ProjectionSender,
    pub scope: String,
    pub tier: Tier,
    pub generation: Uuid,
}

#[derive(Clone)]
pub(crate) struct AssignmentLaunch {
    pub harness_id: String,
    pub model_id: Option<String>,
    pub effort: Option<String>,
    pub tier: Tier,
    pub candidate: String,
    pub several_candidates: bool,
}

impl AssignmentLaunch {
    pub(crate) fn shown_candidate(&self) -> Option<String> {
        self.several_candidates.then(|| self.candidate.clone())
    }

    pub(crate) fn counted_agent(&self) -> CountedAgent {
        CountedAgent {
            harness_id: self.harness_id.clone(),
            model_id: self.model_id.clone(),
        }
    }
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

pub(crate) struct AssignmentEntry {
    pub handle: String,
    pub worker: String,
    pub candidate: Option<String>,
    pub parent_scope: String,
    pub generation: Uuid,
    pub state: AssignmentLifecycle,
    pub cancellation: tokio_util::sync::CancellationToken,
    pub outcome: Option<SubagentOutcome>,
    pub outcome_consumed: bool,
    pub reviews: BTreeMap<String, AssignmentReview>,
    pub open_reviews: OpenReviews,
}

impl AssignmentEntry {
    pub(crate) fn live(&self) -> bool {
        !matches!(
            self.state,
            AssignmentLifecycle::Done
                | AssignmentLifecycle::Failed
                | AssignmentLifecycle::Cancelled
        )
    }

    pub(crate) fn descriptor(&self) -> SubagentDescriptor {
        SubagentDescriptor {
            handle: self.handle.clone(),
            label: self.worker.clone(),
            candidate: self.candidate.clone(),
            state: if self.live() && self.open_reviews.any() {
                AssignmentLifecycle::WaitingForReview
            } else {
                self.state
            },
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
    pub(crate) fn empty(&self) -> bool {
        self.results.is_empty() && self.reviews.is_empty() && self.live.is_empty()
    }
}

#[derive(Clone, Default)]
pub(crate) struct JoinState {
    pub outcomes: usize,
    pub reviews: usize,
    pub review_revisions: BTreeMap<String, u64>,
    pub live: usize,
    pub queued: usize,
}

pub(crate) struct ControlState {
    pub active: Option<ActiveContext>,
    pub assignments: BTreeMap<String, AssignmentEntry>,
    pub next_spawn_seq: u64,
    pub shutting_down: bool,
    pub policy_watcher_epoch: u64,
    pub closing_children: BTreeMap<String, JoinHandle<()>>,
}

pub(crate) struct ControlShared {
    pub token: String,
    pub state: Mutex<ControlState>,
    pub state_changed: Notify,
    pub(crate) candidates_to_choose_from: StdMutex<Vec<TierCandidate>>,
    pub(crate) endpoint: StdMutex<IpcEndpoint>,
    pub(crate) parent: StdMutex<Option<ParentLink>>,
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
