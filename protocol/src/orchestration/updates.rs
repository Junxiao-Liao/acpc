use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::assignments::{AssignmentLifecycle, SubagentDescriptor};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubagentReviewKind {
    Permission,
    Question,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubagentReview {
    pub ticket: String,
    pub handle: String,
    pub label: String,
    pub kind: SubagentReviewKind,
    pub actor: String,
    pub title: String,
    pub detail: String,
    pub revision: u64,
    pub allowed_decisions: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer_schema: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DelegateOutput {
    pub delegated: Vec<SubagentDescriptor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewResolutionStatus {
    Resolved,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewResolutionOutput {
    pub ticket: String,
    pub status: ReviewResolutionStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CancelSubagentStatus {
    Cancelled,
    AlreadyFinished,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CancelSubagentOutput {
    pub handle: String,
    pub label: String,
    pub status: CancelSubagentStatus,
    pub already_finished: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_state: Option<AssignmentLifecycle>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageSubagentStatus {
    Delivered,
    Queued,
    Continued,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MessageSubagentOutput {
    pub handle: String,
    pub status: MessageSubagentStatus,
}
