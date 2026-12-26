use std::collections::HashMap;

use acpc_protocol::events::Event;
use serde_json::Value;
use uuid::Uuid;

use super::database::LocalEventStore;
use super::lineage::{ForkPoint, prefix_events};

pub const DEFAULT_PREFIX_BUDGET_CHARS: usize = 400_000;
const TOOL_OUTCOMES: &str = "\n\n### Tool outcomes\n";
const TOOLS_OMITTED: &str = "\n\n[tool calls omitted]";

pub async fn compile_verbatim_prefix(
    store: &LocalEventStore,
    point: ForkPoint,
    budget_chars: usize,
) -> anyhow::Result<String> {
    let events = prefix_events(store, point.session, point.up_to_seq).await?;
    Ok(render_verbatim(&events, budget_chars))
}

#[derive(Default)]
struct TurnAssembly {
    user: Option<String>,
    assistant: String,
    tools: Vec<String>,
    answers: Vec<String>,
}

fn assemble_turns(events: &[Event]) -> Vec<TurnAssembly> {
    let mut turns: Vec<TurnAssembly> = Vec::new();
    let mut current = TurnAssembly::default();
    let mut open = false;
    let mut pending_tools: HashMap<String, (String, String)> = HashMap::new();
    let mut pending_permissions: HashMap<Uuid, String> = HashMap::new();
    let mut pending_forms: HashMap<Uuid, String> = HashMap::new();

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
                ..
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
    turns
}

pub fn render_verbatim(events: &[Event], budget_chars: usize) -> String {
    let turns = assemble_turns(events);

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
        if !turn.answers.is_empty() {
            section.push_str("\n\n### Interactive answers\n");
            section.push_str(&turn.answers.join("\n"));
        }
        if !turn.tools.is_empty() {
            section.push_str(TOOL_OUTCOMES);
            section.push_str(&turn.tools.join("\n"));
        }
        sections.push(section);
    }
    if sections.is_empty() {
        return String::new();
    }
    let header = crate::prompts::HANDOFF_VERBATIM_PREFIX;
    shorten_turns(
        &mut sections,
        budget_chars.saturating_sub(header.chars().count()),
    );
    format!("{header}{}", sections.join("\n\n"))
}

fn shorten_turns(sections: &mut Vec<String>, room: usize) {
    let mut size = characters_of(sections);
    for section in sections.iter_mut() {
        if size <= room {
            return;
        }
        size = size.saturating_sub(omit_tools(section));
    }
    if size <= room {
        return;
    }
    let omitted = turns_to_omit(sections, room);
    if omitted > 0 {
        sections.splice(1..=omitted, [format!("[{omitted} earlier turns omitted]")]);
    }
    for section in sections {
        omit_middle(section, room / 2);
    }
}

fn characters_of(sections: &[String]) -> usize {
    sections
        .iter()
        .map(|section| section.chars().count() + 2)
        .sum()
}

fn turns_to_omit(sections: &[String], room: usize) -> usize {
    let Some((first, later)) = sections.split_first() else {
        return 0;
    };
    let mut left = room.saturating_sub(first.chars().count().min(room / 2));
    let kept = later
        .iter()
        .rev()
        .take_while(|section| {
            let size = section.chars().count() + 2;
            let fits = size <= left;
            left = left.saturating_sub(size);
            fits
        })
        .count();
    later.len() - kept.max(1).min(later.len())
}

fn omit_middle(text: &mut String, limit: usize) {
    let count = text.chars().count();
    if count <= limit {
        return;
    }
    let half = limit / 2;
    let start: String = text.chars().take(half).collect();
    let end: String = text.chars().skip(count - half).collect();
    let omitted = count - 2 * half;
    *text = format!("{start}\n[{omitted} characters omitted]\n{end}");
}

fn omit_tools(section: &mut String) -> usize {
    let Some(start) = section.find(TOOL_OUTCOMES) else {
        return 0;
    };
    let tools = section.split_off(start);
    section.push_str(TOOLS_OMITTED);
    tools
        .chars()
        .count()
        .saturating_sub(TOOLS_OMITTED.chars().count())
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
    pending_tools: &mut HashMap<String, (String, String)>,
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
