use serde::{Deserialize, Serialize};

use crate::elicitation::QuestionAnswerSummary;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct HandoffArtifact {
    pub objective: Option<String>,
    pub decisions: Vec<HandoffDecision>,
    pub touched_files: Vec<HandoffTouchedFile>,
    pub active_plan: Vec<HandoffPlanEntry>,
    pub open_items: Vec<String>,
    pub verification: Vec<HandoffVerification>,
    pub recent_user_requests: Vec<String>,
    pub recent_agent_messages: Vec<String>,
    pub open_errors: Vec<HandoffError>,
    pub worker_outcomes: Vec<HandoffWorkerOutcome>,
    pub workspace_status: Option<String>,
    pub workspace_diff_summary: Option<String>,
    pub next_step: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HandoffDecision {
    pub prompt: String,
    pub outcome: String,
    pub answers: Vec<QuestionAnswerSummary>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HandoffTouchedFile {
    pub path: String,
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HandoffPlanEntry {
    pub status: String,
    pub content: String,
}

impl HandoffPlanEntry {
    pub fn is_finished(&self) -> bool {
        matches!(
            self.status.to_ascii_lowercase().as_str(),
            "completed" | "done" | "cancelled" | "canceled" | "snapshot"
        )
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HandoffVerification {
    pub tool: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HandoffError {
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
    pub error: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HandoffWorkerOutcome {
    pub worker: String,
    pub status: String,
    pub summary: String,
}
