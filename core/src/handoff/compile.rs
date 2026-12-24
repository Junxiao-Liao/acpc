use std::path::Path;

use acpc_protocol::handoff::{HandoffArtifact, HandoffPlanEntry};
use serde_json::json;
use uuid::Uuid;

use crate::handoff::budget::bounded;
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
    let mut artifact = HandoffArtifact {
        objective: facts.objective,
        decisions: facts.decisions,
        touched_files: facts.touched_files,
        active_plan: facts.active_plan,
        open_items: Vec::new(),
        verification: facts.verification,
        recent_user_requests: facts.recent_user_requests,
        recent_agent_messages: facts.recent_agent_messages,
        open_errors: facts.open_errors,
        worker_outcomes: facts.worker_outcomes,
        workspace_status: status,
        workspace_diff_summary: diff,
        next_step: crate::prompts::HANDOFF_NEXT_STEP.trim().to_owned(),
    };
    artifact.open_items = open_items(&artifact.active_plan);
    Ok((
        bounded(artifact),
        u64::try_from(facts.covered_head.max(0)).unwrap_or(0),
    ))
}

fn open_items(plan: &[HandoffPlanEntry]) -> Vec<String> {
    let mut items = Vec::new();
    for entry in plan {
        let status = entry.status.to_ascii_lowercase();
        if matches!(
            status.as_str(),
            "completed" | "done" | "cancelled" | "canceled" | "snapshot"
        ) {
            continue;
        }
        if !items.contains(&entry.content) {
            items.push(entry.content.clone());
        }
    }
    items.truncate(8);
    items
}

pub fn format_handoff(artifact: &HandoffArtifact, summary: Option<&str>) -> anyhow::Result<String> {
    Ok(format!(
        "{}{}{}",
        HANDOFF_PREFIX,
        crate::prompts::HANDOFF_REPLAY_HEADER,
        serde_json::to_string(&json!({"evidence":artifact,"summary":summary}))?
    ))
}
