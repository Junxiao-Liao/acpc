use super::{
    ActiveOrchestration, AgentSlots, Arc, AssignmentLifecycle, AssignmentReview, BTreeMap,
    BTreeSet, CountedAgent, DelegatedTask, DelegationOperation, IpcEndpoint, JoinHandle,
    LocalEventStore, Mutex, Notify, OnceLock, OpenReviews, PathBuf, ProjectionSender, Registry,
    ResearchHandle, ResearchOperation, ResearchRole, ResearchSeat, ReviewResponse, StdMutex,
    SubagentDescriptor, SubagentOutcome, SubagentReview, Tier, TierCandidate, Uuid,
};
use crate::orchestration::AgentsElsewhere;
use crate::orchestration::boards::{BoardSeat, Boards};
use crate::orchestration::permission::ToolLimits;
use crate::orchestration::projection::ProjectionMeta;
use crate::research::{Added, AddedText};
use crate::turn_queue::Cancellation;
use acpc_protocol::orchestration::{BoardOperation, ToolRights};
use tokio::sync::mpsc;

#[derive(Clone)]
pub(crate) struct RuntimeOrchestration {
    pub registry: Registry,
    pub store: LocalEventStore,
    pub local_cwd: PathBuf,
    pub logical_session_id: String,
    pub active: ActiveOrchestration,
    pub delegation_timeout_secs: u64,
    pub root_scope: String,
    pub slots: AgentSlots,
    pub research: Option<ResearchHandle>,
    pub elsewhere: Option<AgentsElsewhere>,
    pub boards: Option<Boards>,
    pub board_of_turn: Option<String>,
}

#[derive(Clone)]
pub(crate) struct ActiveContext {
    pub config: RuntimeOrchestration,
    pub sender: ProjectionSender,
    pub scope: String,
    pub tier: Tier,
    pub generation: Uuid,
}

impl ActiveContext {
    pub(crate) fn is_research_run(&self) -> bool {
        self.tier == Tier::Lead && self.config.research.is_some()
    }

    pub(crate) fn research_seat_for(&self, child: Tier) -> Option<ResearchSeat> {
        let role = match (self.tier, child) {
            (_, Tier::Lead | Tier::Middle) => ResearchRole::Lead,
            (Tier::Lead, Tier::Worker) => ResearchRole::Checker,
            (Tier::Middle | Tier::Worker, Tier::Worker) => ResearchRole::Researcher,
        };
        let handle = self.config.research.clone()?;
        Some(ResearchSeat { handle, role })
    }

    pub(crate) fn led_research(&self) -> Option<&ResearchHandle> {
        self.config
            .research
            .as_ref()
            .filter(|_| self.tier == Tier::Middle)
    }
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
    Message {
        handle: String,
        message: String,
    },
    ResolveReview {
        ticket: String,
        response: ReviewResponse,
    },
    Cancel {
        handle: String,
    },
    Research(ResearchOperation),
    Board(BoardOperation),
}

impl From<DelegationOperation> for WorkerInvocation {
    fn from(operation: DelegationOperation) -> Self {
        match operation {
            DelegationOperation::Delegate { tasks } => Self::Delegate { tasks },
            DelegationOperation::Message { handle, message } => Self::Message { handle, message },
            DelegationOperation::ResolveReview { ticket, response } => {
                Self::ResolveReview { ticket, response }
            }
            DelegationOperation::Cancel { handle } => Self::Cancel { handle },
            DelegationOperation::Research(operation) => Self::Research(operation),
            DelegationOperation::Board(operation) => Self::Board(operation),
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
    pub cancellation: Cancellation,
    pub follow_up: Arc<AddedText>,
    pub steer_tx: Option<mpsc::UnboundedSender<Added>>,
    pub meta: ProjectionMeta,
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
            label: label_beside(&self.handle, &self.worker),
            candidate: self.candidate.clone(),
            state: if self.live() && self.open_reviews.any() {
                AssignmentLifecycle::WaitingForReview
            } else {
                self.state
            },
        }
    }
}

pub(crate) fn label_beside(handle: &str, label: &str) -> Option<String> {
    (label != handle).then(|| label.to_owned())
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
    pub(crate) tier: OnceLock<Tier>,
    pub(crate) candidates_to_choose_from: StdMutex<Vec<TierCandidate>>,
    pub(crate) endpoint: StdMutex<IpcEndpoint>,
    pub(crate) parent: StdMutex<Option<ParentLink>>,
    pub(crate) research: OnceLock<ResearchSeat>,
    pub(crate) board: OnceLock<BoardSeat>,
    pub(crate) root_added_text: StdMutex<Option<Arc<AddedText>>>,
    pub(crate) tool_limits: OnceLock<Arc<ToolLimits>>,
    pub(crate) warned_harnesses: StdMutex<BTreeSet<String>>,
}

impl ControlShared {
    pub(crate) fn limit_tools(&self, rights: ToolRights) {
        if !rights.allow_everything() {
            let _ = self.tool_limits.set(ToolLimits::new(rights));
        }
    }

    pub(crate) fn tool_limits(&self) -> Option<&Arc<ToolLimits>> {
        self.tool_limits.get()
    }

    pub(crate) fn tool_rights(&self) -> ToolRights {
        self.tool_limits()
            .map_or_default(|limits| limits.rights.clone())
    }

    pub(crate) fn first_warning_about(&self, harness_id: &str) -> bool {
        self.warned_harnesses
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(harness_id.to_owned())
    }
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
