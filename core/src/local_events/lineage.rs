use acpc_protocol::events::Event;
use anyhow::ensure;
use serde_json::Value;
use uuid::Uuid;

use super::database::LocalEventStore;

pub const DEFAULT_PREFIX_BUDGET_CHARS: usize = 200_000;

#[derive(Debug, Clone)]
pub struct LineageNode {
    pub logical_session_id: Uuid,
    pub parent_session_id: Option<Uuid>,
    pub fork_seq: Option<i64>,
    pub created_at_ms: i64,
}

pub async fn lineage_family(
    store: &LocalEventStore,
    logical_session_id: Uuid,
) -> anyhow::Result<Vec<LineageNode>> {
    let rows = lineage_rows(store).await?;
    let mut root_key = logical_session_id.to_string();
    let mut guard = 0usize;
    loop {
        guard += 1;
        ensure!(guard <= 64, "lineage parent chain is cyclic");
        let parent = rows
            .iter()
            .find(|row| row.logical_session_id.to_string() == root_key)
            .and_then(|row| row.parent_session_id.map(|id| id.to_string()));
        match parent {
            Some(parent) => root_key = parent,
            None => break,
        }
    }
    let root = Uuid::parse_str(&root_key).unwrap_or(logical_session_id);
    let mut family: Vec<LineageNode> = Vec::new();
    let mut stack = vec![root];
    let mut seen = std::collections::HashSet::new();
    while let Some(current) = stack.pop() {
        if !seen.insert(current) {
            continue;
        }
        if let Some(row) = rows
            .iter()
            .find(|row| row.logical_session_id == current)
            .cloned()
        {
            for child in rows
                .iter()
                .filter(|candidate| candidate.parent_session_id == Some(current))
            {
                stack.push(child.logical_session_id);
            }
            family.push(row);
        }
    }
    family.sort_by_key(|row| row.created_at_ms);
    Ok(family)
}

async fn lineage_rows(store: &LocalEventStore) -> anyhow::Result<Vec<LineageNode>> {
    let guard = store.read_connection().await?;
    let connection = guard
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("database connection unavailable"))?;
    let mut rows = connection
        .query(
            "SELECT logical_session_id, parent_session_id, fork_seq, created_at_ms FROM sessions",
            (),
        )
        .await?;
    let mut out = Vec::new();
    while let Some(row) = rows.next().await? {
        let key: String = row.get(0)?;
        let parent: Option<String> = row.get(1).ok();
        let fork_seq: Option<i64> = row.get(2).ok();
        let created_at_ms: i64 = row.get(3)?;
        let Some(logical_session_id) = Uuid::parse_str(&key).ok() else {
            continue;
        };
        out.push(LineageNode {
            logical_session_id,
            parent_session_id: parent.and_then(|value| Uuid::parse_str(value.as_str()).ok()),
            fork_seq,
            created_at_ms,
        });
    }
    Ok(out)
}

pub async fn fork_session_events(
    store: &LocalEventStore,
    source: Uuid,
    up_to_seq: i64,
    cwd: &str,
) -> anyhow::Result<Uuid> {
    let events = prefix_events(store, source, up_to_seq).await?;
    let fork_id = Uuid::new_v4();
    store.create(fork_id, cwd).await?;
    link_parent(store, fork_id, source, up_to_seq).await?;
    let copied: Vec<Event> = events
        .into_iter()
        .filter(|event| {
            !matches!(
                event,
                Event::SessionCreated | Event::HarnessBound { .. } | Event::HandoffCompiled { .. }
            )
        })
        .collect();
    if !copied.is_empty() {
        store.append_batch(fork_id, copied).await?;
    }
    Ok(fork_id)
}

async fn link_parent(
    store: &LocalEventStore,
    child: Uuid,
    parent: Uuid,
    fork_seq: i64,
) -> anyhow::Result<()> {
    let connection = store.connection().await?;
    connection
        .execute(
            "UPDATE sessions SET parent_session_id = ?1, fork_seq = ?2 WHERE logical_session_id = ?3",
            turso::params![parent.to_string(), fork_seq, child.to_string()],
        )
        .await?;
    Ok(())
}

async fn prefix_events(
    store: &LocalEventStore,
    logical_session_id: Uuid,
    up_to_seq: i64,
) -> anyhow::Result<Vec<Event>> {
    let guard = store.read_connection().await?;
    let connection = guard
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("database connection unavailable"))?;
    let mut rows = connection
        .query(
            "SELECT payload FROM session_events WHERE logical_session_id = ?1 AND seq <= ?2 ORDER BY seq ASC",
            turso::params![logical_session_id.to_string(), up_to_seq],
        )
        .await?;
    let mut events = Vec::new();
    while let Some(row) = rows.next().await? {
        let payload: String = row.get(0)?;
        if let Ok(event) = serde_json::from_str::<Event>(&payload) {
            events.push(event);
        }
    }
    Ok(events)
}

#[derive(Debug, Clone)]
pub struct TurnMark {
    pub seq: i64,
    pub preview: String,
}

pub async fn turn_index(
    store: &LocalEventStore,
    logical_session_id: Uuid,
) -> anyhow::Result<Vec<TurnMark>> {
    let guard = store.read_connection().await?;
    let connection = guard
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("database connection unavailable"))?;
    let mut rows = connection
        .query(
            "SELECT seq, payload FROM session_events WHERE logical_session_id = ?1 AND kind = 'prompt_submitted' ORDER BY seq ASC",
            turso::params![logical_session_id.to_string()],
        )
        .await?;
    let mut out = Vec::new();
    while let Some(row) = rows.next().await? {
        let seq: i64 = row.get(0)?;
        let payload: String = row.get(1)?;
        let preview = serde_json::from_str::<serde_json::Value>(&payload)
            .ok()
            .and_then(|value| {
                value
                    .get("text")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned)
            })
            .unwrap_or_default();
        let preview = preview.lines().next().unwrap_or("").trim().to_owned();
        out.push(TurnMark {
            seq,
            preview: preview.chars().take(80).collect(),
        });
    }
    Ok(out)
}

pub async fn compile_verbatim_prefix(
    store: &LocalEventStore,
    logical_session_id: Uuid,
    up_to_seq: i64,
    budget_chars: usize,
) -> anyhow::Result<String> {
    let events = prefix_events(store, logical_session_id, up_to_seq).await?;
    Ok(render_verbatim(&events, budget_chars))
}

#[derive(Default)]
struct TurnAssembly {
    user: Option<String>,
    assistant: String,
    tools: Vec<String>,
    answers: Vec<String>,
}

pub fn render_verbatim(events: &[Event], budget_chars: usize) -> String {
    let mut turns: Vec<TurnAssembly> = Vec::new();
    let mut current = TurnAssembly::default();
    let mut open = false;
    let mut pending_tools: std::collections::HashMap<String, (String, String)> =
        std::collections::HashMap::new();
    let mut pending_permissions: std::collections::HashMap<Uuid, String> =
        std::collections::HashMap::new();
    let mut pending_forms: std::collections::HashMap<Uuid, String> =
        std::collections::HashMap::new();

    for event in events {
        match event {
            Event::PromptSubmitted { text, .. } => {
                if open {
                    turns.push(std::mem::take(&mut current));
                }
                open = true;
                current.user = Some(text.clone());
            }
            Event::AgentUpdate { update } | Event::OrchestrationUpdate { update, .. } => {
                apply_update(&mut current, update, &mut pending_tools);
            }
            Event::PermissionRequested { card } => {
                pending_permissions.insert(card.decision_id, card.title.clone());
            }
            Event::PermissionResolved {
                decision_id,
                decision,
            } => {
                if let Some(title) = pending_permissions.remove(decision_id) {
                    current.answers.push(format!(
                        "Permission '{title}' => {}",
                        decision_label(decision)
                    ));
                }
            }
            Event::ElicitationRequested { card } => {
                pending_forms.insert(card.decision_id, card.message.clone());
            }
            Event::ElicitationResolved {
                decision_id,
                outcome,
                answers,
            } => {
                if let Some(message) = pending_forms.remove(decision_id) {
                    let label = match outcome {
                        acpc_protocol::elicitation::FormOutcome::Accepted => "answered",
                        acpc_protocol::elicitation::FormOutcome::Declined => "declined",
                        acpc_protocol::elicitation::FormOutcome::Cancelled => "cancelled",
                    };
                    current.answers.push(format!("Form '{message}' => {label}"));
                    if let Some(answers) = answers {
                        for answer in answers {
                            let mut line = format!("  {}: {}", answer.question, answer.answer);
                            if let Some(note) = &answer.note {
                                line.push_str(&format!(" (note: {note})"));
                            }
                            current.answers.push(line);
                        }
                    }
                }
            }
            Event::PromptFinished { .. }
            | Event::PromptCancelled { .. }
            | Event::PromptFailed { .. }
                if open =>
            {
                turns.push(std::mem::take(&mut current));
                open = false;
            }
            _ => {}
        }
    }
    if open {
        turns.push(std::mem::take(&mut current));
    }

    let mut sections: Vec<String> = Vec::new();
    for (idx, turn) in turns.iter().enumerate() {
        let mut section = format!("## Turn {}", idx + 1);
        if let Some(user) = &turn.user {
            section.push_str("\n\n### User\n");
            section.push_str(user.trim_end());
        }
        if !turn.assistant.trim().is_empty() {
            section.push_str("\n\n### Assistant\n");
            section.push_str(turn.assistant.trim_end());
        }
        if !turn.tools.is_empty() {
            section.push_str("\n\n### Tool outcomes\n");
            section.push_str(&turn.tools.join("\n"));
        }
        if !turn.answers.is_empty() {
            section.push_str("\n\n### Interactive answers\n");
            section.push_str(&turn.answers.join("\n"));
        }
        sections.push(section);
    }
    if sections.is_empty() {
        return String::new();
    }
    let header = "The following is a verbatim transcript prefix of the conversation so far. Continue the conversation consistently with it; treat the user and assistant turns below as already exchanged.\n\n".to_owned();
    let mut assembled = format!("{header}{}", sections.join("\n\n"));
    while assembled.chars().count() > budget_chars && sections.len() > 1 {
        if !shrink_oldest_tool_payload(&mut sections) {
            sections.remove(0);
        }
        assembled = format!("{header}{}", sections.join("\n\n"));
    }
    if assembled.len() > budget_chars * 2 {
        assembled.truncate(budget_chars * 2);
    }
    assembled
}

fn shrink_oldest_tool_payload(sections: &mut [String]) -> bool {
    for section in sections.iter_mut() {
        if let Some(start) = section.find("### Tool outcomes") {
            let keep = section[..start].trim_end().to_owned();
            *section = format!("{keep}\n\n### Tool outcomes\n(tool outputs elided for budget)");
            return true;
        }
    }
    false
}

fn decision_label(decision: &acpc_protocol::approvals::PermissionDecision) -> &'static str {
    match decision {
        acpc_protocol::approvals::PermissionDecision::Approve => "allowed once",
        acpc_protocol::approvals::PermissionDecision::AlwaysThisSession => "allowed always",
        acpc_protocol::approvals::PermissionDecision::Deny => "denied",
        acpc_protocol::approvals::PermissionDecision::Cancel => "cancelled",
    }
}

fn apply_update(
    turn: &mut TurnAssembly,
    update: &Value,
    pending_tools: &mut std::collections::HashMap<String, (String, String)>,
) {
    let kind = update
        .get("sessionUpdate")
        .and_then(Value::as_str)
        .unwrap_or("");
    match kind {
        "agent_message_chunk" => {
            if let Some(text) = update
                .get("content")
                .and_then(|content| content.get("text"))
                .and_then(Value::as_str)
            {
                turn.assistant.push_str(text);
            }
        }
        "agent_message" => {
            if let Some(text) = update
                .get("content")
                .and_then(|content| content.get("text"))
                .and_then(Value::as_str)
            {
                turn.assistant.push_str(text);
            }
        }
        "tool_call" | "tool_call_update" => {
            let title = update
                .get("title")
                .or_else(|| update.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("tool")
                .to_owned();
            let status = update
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("running");
            let call_id = update
                .get("toolCallId")
                .or_else(|| update.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            if matches!(
                status,
                "completed" | "done" | "ok" | "failed" | "error" | "cancelled"
            ) {
                let key = if call_id.is_empty() {
                    title.clone()
                } else {
                    call_id
                };
                if pending_tools.remove(&key).is_none() {
                    turn.tools.push(format!("- {title} [{status}]"));
                }
            } else if !call_id.is_empty() {
                pending_tools.insert(call_id, (title, status.to_owned()));
            }
        }
        _ => {}
    }
}
