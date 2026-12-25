use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::approvals::{PermissionCard, PermissionDecision};
use crate::elicitation::{ElicitationCard, FormOutcome};
use crate::orchestration::ResearchRequest;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionEvent {
    pub logical_session_id: Uuid,
    pub seq: i64,
    #[serde(flatten)]
    pub event: Event,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    SessionCreated,
    HarnessBound {
        harness_id: String,
        native_session_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model_id: Option<String>,
    },
    HandoffCompiled {
        from_harness: String,
        to_harness: String,
        summarized: bool,
    },
    PromptQueued {
        turn_id: Uuid,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        research: Option<ResearchRequest>,
    },
    PromptSubmitted {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        turn_id: Option<Uuid>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source_turn_id: Option<Uuid>,
        #[serde(default, skip_serializing_if = "is_false")]
        steered: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        research: Option<ResearchRequest>,
    },
    AgentUpdate {
        update: Value,
    },
    OrchestrationUpdate {
        session_id: String,
        update: Value,
    },
    PromptCancelRequested {
        turn_id: Uuid,
    },
    PromptCancelled {
        turn_id: Uuid,
    },
    PromptFinished {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        turn_id: Option<Uuid>,
    },
    PromptFailed {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        turn_id: Option<Uuid>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    QueuedPromptDiscarded {
        turn_id: Uuid,
    },
    PermissionRequested {
        card: PermissionCard,
    },
    PermissionResolved {
        decision_id: Uuid,
        decision: PermissionDecision,
        #[serde(default, skip_serializing_if = "is_false")]
        answered_by_user: bool,
    },
    PermissionWithdrawn {
        decision_id: Uuid,
    },
    ElicitationRequested {
        card: ElicitationCard,
    },
    ElicitationResolved {
        decision_id: Uuid,
        outcome: FormOutcome,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        answers: Option<Vec<crate::elicitation::QuestionAnswerSummary>>,
    },
}

pub fn merge_subagent_event(previous: &SessionEvent, mut latest: SessionEvent) -> SessionEvent {
    let (Event::AgentUpdate {
        update: previous_update,
    }
    | Event::OrchestrationUpdate {
        update: previous_update,
        ..
    }) = &previous.event
    else {
        return latest;
    };
    let (Event::AgentUpdate {
        update: latest_update,
    }
    | Event::OrchestrationUpdate {
        update: latest_update,
        ..
    }) = &mut latest.event
    else {
        return latest;
    };
    if let (Some(base), Some(patch)) = (previous_update.as_object(), latest_update.as_object_mut())
    {
        let mut merged = base.clone();
        for (key, value) in patch.iter() {
            merged.insert(key.clone(), value.clone());
        }
        *latest_update = Value::Object(merged);
    }
    latest
}

fn is_false(value: &bool) -> bool {
    !*value
}
