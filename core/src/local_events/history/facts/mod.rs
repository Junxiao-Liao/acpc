use std::collections::BTreeMap;

use acpc_protocol::elicitation::{FormOutcome, QuestionAnswerSummary};
use acpc_protocol::events::{Event, SessionEvent};
use acpc_protocol::handoff::{
    HandoffDecision, HandoffError, HandoffPlanEntry, HandoffTouchedFile, HandoffVerification,
    HandoffWorkerOutcome,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::diagnostics::redact_secrets;
use crate::handoff::shorten_characters;
use crate::orchestration::answer_text::end_of_text;

const RECENT_LIMIT: usize = 12;
const ACTIVE_PLAN_LIMIT: usize = 50;
const DECISION_LIMIT: usize = 24;
const TOUCHED_FILE_LIMIT: usize = 100;
const OPEN_ERROR_LIMIT: usize = 24;
const VERIFICATION_LIMIT: usize = 24;
const WORKER_OUTCOME_LIMIT: usize = 24;
const REQUEST_CHARACTERS: usize = 16_000;
const ANSWER_CHARACTERS: usize = 4_000;
const ACTIVE_TOOL_LIMIT: usize = 32;
const WORKER_REPORT_LIMIT: usize = 32;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct HandoffFacts {
    pub covered_head: i64,
    pub objective: Option<String>,
    #[serde(default)]
    pub decisions: Vec<HandoffDecision>,
    #[serde(default)]
    pub touched_files: Vec<HandoffTouchedFile>,
    #[serde(default)]
    pub active_plan: Vec<HandoffPlanEntry>,
    #[serde(default)]
    pub verification: Vec<HandoffVerification>,
    pub recent_user_requests: Vec<String>,
    pub recent_agent_messages: Vec<String>,
    #[serde(default)]
    pub open_errors: Vec<HandoffError>,
    #[serde(default)]
    pub worker_outcomes: Vec<HandoffWorkerOutcome>,
    #[serde(default)]
    current_agent: String,
    #[serde(default)]
    active_tools: BTreeMap<String, ToolCallState>,
    #[serde(default)]
    pending_elicitations: BTreeMap<String, String>,
    #[serde(default)]
    worker_reports: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct ToolCallState {
    title: Option<String>,
    kind: Option<String>,
    paths: Vec<String>,
    target: Option<String>,
}

mod tools;
mod turns;
mod workers;

fn push_bounded_vec(queue: &mut Vec<String>, value: String) {
    if value.trim().is_empty() {
        return;
    }
    if queue.len() == RECENT_LIMIT {
        queue.remove(0);
    }
    queue.push(value);
}

fn push_bounded_item<T>(queue: &mut Vec<T>, limit: usize, value: T) {
    if queue.len() == limit {
        queue.remove(0);
    }
    queue.push(value);
}

pub(crate) fn clean(text: &str) -> String {
    clean_limit(text, ANSWER_CHARACTERS)
}

fn clean_limit(text: &str, limit: usize) -> String {
    let mut cleaned = redact_secrets(text)
        .chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect::<String>()
        .trim()
        .to_owned();
    shorten_characters(&mut cleaned, limit);
    cleaned
}

fn end_of_answer(text: &str) -> String {
    let cleaned = clean_limit(text, usize::MAX);
    end_of_text(&cleaned, ANSWER_CHARACTERS).into_owned()
}

fn keep_end(text: &mut String) {
    if text.len() > 4 * ANSWER_CHARACTERS {
        let start = text.ceil_char_boundary(text.len() - 2 * ANSWER_CHARACTERS);
        text.drain(..start);
    }
}

pub(crate) fn agent_text(update: &Value) -> Option<(String, bool)> {
    let kind = update.get("sessionUpdate")?.as_str()?;
    if kind != "agent_message_chunk" && kind != "agent_message" {
        return None;
    }
    let content = update.get("content")?;
    let text = if let Some(parts) = content.as_array() {
        parts
            .iter()
            .filter_map(|part| part.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("")
    } else {
        content.get("text").and_then(Value::as_str)?.to_owned()
    };
    Some((text, kind == "agent_message"))
}

fn compact_text(text: &str, limit: usize) -> String {
    clean_limit(
        &text.split_whitespace().collect::<Vec<_>>().join(" "),
        limit,
    )
}

fn exit_code(update: &Value) -> Option<i64> {
    update
        .get("rawOutput")
        .and_then(|output| output.get("exitCode"))
        .or_else(|| update.get("exitCode"))
        .or_else(|| update.get("exit_code"))
        .and_then(Value::as_i64)
}
