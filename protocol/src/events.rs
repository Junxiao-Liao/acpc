use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::approvals::{PermissionCard, PermissionDecision};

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
    },
    HandoffCompiled {
        from_harness: String,
        to_harness: String,
        summarized: bool,
    },
    PromptSubmitted {
        text: String,
    },
    AgentUpdate {
        update: Value,
    },
    PromptFinished,
    PromptFailed,
    PermissionRequested {
        card: PermissionCard,
    },
    PermissionResolved {
        decision_id: Uuid,
        decision: PermissionDecision,
    },
}
