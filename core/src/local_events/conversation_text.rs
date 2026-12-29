use std::collections::{HashMap, HashSet};

use acpc_protocol::events::Event;
use serde_json::Value;
use uuid::Uuid;

use super::LocalEventStore;
use super::history::facts::agent_text;

pub(crate) const LARGEST_PROMPT_BYTES: usize = 100_000;
const TOOL_OUTCOMES: &str = "\n\n### Tool outcomes\n";
const TOOLS_OMITTED: &str = "\n\n[tool calls omitted]";

pub(crate) fn room_beside(context_window: Option<u64>, other_bytes: usize) -> usize {
    let window = context_window.and_then(|tokens| usize::try_from(tokens).ok());
    let whole_prompt = window.map_or(LARGEST_PROMPT_BYTES, |tokens| {
        tokens.min(LARGEST_PROMPT_BYTES)
    });
    whole_prompt
        .saturating_sub(other_bytes)
        .max(whole_prompt / 4)
}

pub(crate) async fn conversation_text(
    store: &LocalEventStore,
    session: Uuid,
    up_to_seq: i64,
    bytes: usize,
) -> anyhow::Result<String> {
    let events = store.lead_events(session, up_to_seq).await?;
    let turns = assemble_turns(&session.to_string(), &events);
    Ok(render_turns(&turns, bytes))
}

#[derive(Default)]
struct TurnAssembly {
    user: Option<String>,
    assistant: String,
    last_message_id: Option<String>,
    tool_started_since_text: bool,
    tools: Vec<String>,
    answers: Vec<String>,
}

#[derive(Default)]
struct ToolTitles {
    started: HashMap<String, String>,
    listed: HashSet<String>,
}

fn assemble_turns(lead: &str, events: &[Event]) -> Vec<TurnAssembly> {
    let mut turns: Vec<TurnAssembly> = Vec::new();
    let mut current = TurnAssembly::default();
    let mut open = false;
    let mut titles = ToolTitles::default();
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
            Event::AgentUpdate { update } => apply_update(&mut current, update, &mut titles),
            Event::OrchestrationUpdate { session_id, update } if session_id == lead => {
                apply_update(&mut current, update, &mut titles);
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

fn render_turns(turns: &[TurnAssembly], bytes: usize) -> String {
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
    shorten_turns(&mut sections, bytes);
    sections.join("\n\n")
}

fn shorten_turns(sections: &mut Vec<String>, room: usize) {
    let mut size = bytes_of(sections);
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
    let share = room.saturating_sub(100) / 2;
    for section in sections {
        omit_middle(section, share);
    }
}

fn bytes_of(sections: &[String]) -> usize {
    sections.iter().map(|section| section.len() + 2).sum()
}

fn turns_to_omit(sections: &[String], room: usize) -> usize {
    let Some((first, later)) = sections.split_first() else {
        return 0;
    };
    let mut left = room.saturating_sub(100 + first.len().min(room / 2));
    let kept = later
        .iter()
        .rev()
        .take_while(|section| {
            let size = section.len() + 2;
            let fits = size <= left;
            left = left.saturating_sub(size);
            fits
        })
        .count();
    later.len() - kept.max(1).min(later.len())
}

fn omit_middle(text: &mut String, limit: usize) {
    if text.len() <= limit {
        return;
    }
    let half = limit.saturating_sub(40) / 2;
    let start = &text[..text.floor_char_boundary(half)];
    let end = &text[text.ceil_char_boundary(text.len() - half)..];
    let omitted = text.len() - start.len() - end.len();
    *text = format!("{start}\n[{omitted} bytes omitted]\n{end}");
}

fn omit_tools(section: &mut String) -> usize {
    let Some(start) = section.find(TOOL_OUTCOMES) else {
        return 0;
    };
    let tools = section.split_off(start);
    section.push_str(TOOLS_OMITTED);
    tools.len().saturating_sub(TOOLS_OMITTED.len())
}

fn decision_label(decision: &acpc_protocol::approvals::PermissionDecision) -> &'static str {
    match decision {
        acpc_protocol::approvals::PermissionDecision::Approve => "allowed once",
        acpc_protocol::approvals::PermissionDecision::AlwaysThisSession => "allowed always",
        acpc_protocol::approvals::PermissionDecision::Deny => "denied",
        acpc_protocol::approvals::PermissionDecision::Cancel => "cancelled",
    }
}

fn apply_update(turn: &mut TurnAssembly, update: &Value, titles: &mut ToolTitles) {
    let text_of = |field: &str| update.get(field).and_then(Value::as_str);
    match text_of("sessionUpdate") {
        Some(kind @ ("tool_call" | "tool_call_update")) => {
            turn.tool_started_since_text |= kind == "tool_call";
            let named = text_of("title").or_else(|| text_of("name"));
            let id = text_of("toolCallId").or_else(|| text_of("id"));
            let known = id.and_then(|id| titles.started.get(id));
            let title = named
                .map(str::to_owned)
                .or_else(|| known.cloned())
                .unwrap_or_else(|| "tool".to_owned());
            let status = text_of("status").unwrap_or("running");
            let has_ended = matches!(
                status,
                "completed" | "done" | "ok" | "failed" | "error" | "cancelled"
            );
            let key = id.unwrap_or(&title).to_owned();
            if !has_ended {
                titles.listed.remove(&key);
            } else if id.is_none() || titles.listed.insert(key.clone()) {
                turn.tools.push(format!("- {title} [{status}]"));
            }
            titles.started.insert(key, title);
        }
        Some("subagent_update") => {
            let ended = ended_worker(update).filter(|line| !turn.tools.contains(line));
            turn.tools.extend(ended);
        }
        _ => {
            if let Some((text, _)) = agent_text(update) {
                add_answer_text(turn, &text, text_of("messageId"));
            }
        }
    }
}

fn add_answer_text(turn: &mut TurnAssembly, text: &str, message_id: Option<&str>) {
    let is_new_message = match (turn.last_message_id.as_deref(), message_id) {
        (Some(last), Some(current)) => last != current,
        _ => turn.tool_started_since_text,
    };
    if is_new_message && !turn.assistant.is_empty() {
        turn.assistant.truncate(turn.assistant.trim_end().len());
        turn.assistant.push_str("\n\n");
    }
    turn.assistant.push_str(text);
    turn.last_message_id = message_id.map(str::to_owned);
    turn.tool_started_since_text = false;
}

fn ended_worker(update: &Value) -> Option<String> {
    let state = update.get("state")?;
    let ended_with = state.get("stopReason").and_then(Value::as_str)?;
    let name = ["worker_name", "title", "sessionId"]
        .into_iter()
        .find_map(|field| update.get(field).and_then(Value::as_str))?;
    (state.get("state").and_then(Value::as_str) == Some("idle"))
        .then(|| format!("- worker {name} [{ended_with}]"))
}
