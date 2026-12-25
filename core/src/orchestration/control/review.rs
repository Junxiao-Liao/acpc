use super::{Arc, SubagentReview, Uuid, ValidatedForm, Value, Version, oneshot};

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

#[derive(Clone, Default)]
pub(crate) struct OpenReviews(Arc<()>);

impl OpenReviews {
    pub(crate) fn any(&self) -> bool {
        Arc::strong_count(&self.0) > 1
    }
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
    pub blocked_agents: Vec<OpenReviews>,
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
    pub(crate) fn view(&self) -> SubagentReview {
        let answer_schema = match &self.expectation {
            ReviewExpectation::Form { schema } => Some(schema.schema.clone()),
            ReviewExpectation::Permission { .. } => None,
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
