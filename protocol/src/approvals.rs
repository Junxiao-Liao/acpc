use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionDecision {
    Approve,
    Deny,
    AlwaysThisSession,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DecisionAcknowledgment {
    Resolved,
    AlreadyResolved,
    Unknown,
    Invalid,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PermissionCard {
    pub decision_id: Uuid,
    pub title: String,
    pub can_approve: bool,
    pub can_deny: bool,
    pub can_always_this_session: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub web_for_research: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
}
