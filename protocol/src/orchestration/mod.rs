mod assignments;
mod requests;
mod research;
mod updates;

pub use assignments::{
    AssignmentLifecycle, AssignmentOutcomeStatus, SubagentDescriptor, SubagentFailureClass,
    SubagentOutcome, Tier,
};
pub use requests::{
    DELEGATION_ACTION_LIMIT, DELEGATION_BATCH_LIMIT, DELEGATION_MAX_TIMEOUT_SECS,
    DELEGATION_TASK_LIMIT_BYTES, DelegatedTask, DelegationOperation, ReviewResponse,
    parse_delegation_operation, parse_fallback_operations,
};
pub use research::{ResearchDepth, ResearchRequest};
pub use updates::{
    CancelSubagentOutput, CancelSubagentStatus, DelegateOutput, ReviewResolutionOutput,
    ReviewResolutionStatus, SubagentReview, SubagentReviewKind,
};
