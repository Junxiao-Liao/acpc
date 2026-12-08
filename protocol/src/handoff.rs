use serde::Serialize;

#[derive(Serialize)]
pub struct HandoffArtifact {
    pub objective: Option<String>,
    pub recent_user_requests: Vec<String>,
    pub recent_agent_messages: Vec<String>,
    pub open_errors: Vec<String>,
    pub workspace_status: Option<String>,
    pub workspace_diff_summary: Option<String>,
    pub next_step: String,
}
