use std::path::Path;

use acpc_protocol::handoff::HandoffArtifact;
use serde_json::json;
use uuid::Uuid;

use crate::handoff::workspace_git;
use crate::local_events::LocalEventStore;

pub(crate) const HANDOFF_PREFIX: &str = crate::prompts::HANDOFF_PREFIX;
pub(crate) const SUMMARIZE_PREFIX: &str = crate::prompts::SUMMARIZE_PREFIX;

pub async fn compile_handoff(
    store: &LocalEventStore,
    id: Uuid,
    local_cwd: Option<&Path>,
) -> anyhow::Result<(HandoffArtifact, u64)> {
    let facts = store.handoff_facts(id).await?.flushed();
    let (status, diff) = match local_cwd {
        Some(cwd) => workspace_git::snapshot(cwd).await,
        None => (None, None),
    };
    Ok((
        HandoffArtifact {
            objective: facts.objective,
            recent_user_requests: facts.recent_user_requests,
            recent_agent_messages: facts.recent_agent_messages,
            open_errors: facts.open_errors,
            workspace_status: status,
            workspace_diff_summary: diff,
            next_step: crate::prompts::HANDOFF_NEXT_STEP.trim().to_owned(),
        },
        u64::try_from(facts.covered_head.max(0)).unwrap_or(0),
    ))
}

pub fn format_handoff(artifact: &HandoffArtifact, summary: Option<&str>) -> anyhow::Result<String> {
    Ok(format!(
        "{}{}{}",
        HANDOFF_PREFIX,
        crate::prompts::HANDOFF_REPLAY_HEADER,
        serde_json::to_string(&json!({"evidence":artifact,"summary":summary}))?
    ))
}
