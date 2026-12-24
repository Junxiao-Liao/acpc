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

const RECENT_LIMIT: usize = 6;
const DECISION_LIMIT: usize = 8;
const TOUCHED_FILE_LIMIT: usize = 32;
const OPEN_ERROR_LIMIT: usize = 10;
const VERIFICATION_LIMIT: usize = 8;
const WORKER_OUTCOME_LIMIT: usize = 8;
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

impl HandoffFacts {
    pub(crate) fn apply(&mut self, record: &SessionEvent) {
        self.covered_head = self.covered_head.max(record.seq);
        match &record.event {
            Event::PromptSubmitted { text, .. } => {
                self.flush_agent();
                let text = clean(text);
                if self.objective.is_none() && !text.trim().is_empty() {
                    self.objective = Some(text.clone());
                }
                push_bounded_vec(&mut self.recent_user_requests, text);
            }
            Event::AgentUpdate { update } => self.apply_agent_update(update, None),
            Event::OrchestrationUpdate { update, .. } => {
                let tier = update.get("tier").and_then(Value::as_str);
                self.apply_agent_update(update, tier);
            }
            Event::ElicitationRequested { card, .. } => {
                let message = clean_limit(&card.message, 240);
                if !message.is_empty() {
                    self.pending_elicitations
                        .insert(card.decision_id.to_string(), message);
                }
            }
            Event::ElicitationResolved {
                decision_id,
                outcome,
                answers,
            } => {
                let prompt = self
                    .pending_elicitations
                    .remove(&decision_id.to_string())
                    .unwrap_or_default();
                let outcome = match outcome {
                    FormOutcome::Accepted => "accepted",
                    FormOutcome::Declined => "declined",
                    FormOutcome::Cancelled => "cancelled",
                }
                .to_owned();
                let answers = answers
                    .as_deref()
                    .unwrap_or(&[])
                    .iter()
                    .map(clean_answer)
                    .filter(|answer| {
                        !answer.question.is_empty()
                            || !answer.answer.is_empty()
                            || answer.note.as_deref().is_some_and(|text| !text.is_empty())
                    })
                    .collect::<Vec<_>>();
                if !prompt.is_empty() || !answers.is_empty() {
                    push_bounded_item(&mut self.decisions, DECISION_LIMIT, HandoffDecision {
                        prompt,
                        outcome,
                        answers,
                    });
                }
            }
            Event::PromptFinished { .. } | Event::PromptCancelled { .. } => self.flush_agent(),
            Event::PromptFailed { reason, .. } => {
                self.flush_agent();
                self.push_error(HandoffError {
                    source: "prompt".to_owned(),
                    kind: Some("prompt".to_owned()),
                    paths: Vec::new(),
                    error: compact_text(reason.as_deref().unwrap_or("failed"), 240),
                    origin: None,
                });
            }
            _ => {}
        }
    }

    pub(crate) fn flushed(mut self) -> Self {
        self.flush_agent();
        self.current_agent.clear();
        self
    }

    fn flush_agent(&mut self) {
        if self.current_agent.is_empty() {
            return;
        }
        let text = clean(&self.current_agent);
        push_bounded_vec(&mut self.recent_agent_messages, text);
        self.current_agent.clear();
    }

    fn apply_agent_update(&mut self, update: &Value, tier: Option<&str>) {
        if tier.is_none() || tier == Some("lead") {
            match agent_text(update) {
                Some((text, true)) => {
                    self.flush_agent();
                    push_bounded_vec(&mut self.recent_agent_messages, clean(&text));
                }
                Some((text, false)) => {
                    let remaining = 800usize.saturating_sub(self.current_agent.len());
                    self.current_agent.extend(text.chars().take(remaining));
                }
                None => {}
            }
            if update.get("sessionUpdate").and_then(Value::as_str) == Some("plan_update") {
                self.apply_plan_update(update);
            }
        }
        let origin = update
            .get("worker_name")
            .and_then(Value::as_str)
            .map(str::to_owned);
        self.apply_worker_message(update);
        self.apply_tool_update(update, origin.as_deref());
        self.apply_subagent_update(update);
    }

    fn apply_plan_update(&mut self, update: &Value) {
        let Some(plan) = update.get("plan") else {
            return;
        };
        let mut entries = plan
            .get("entries")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        let content = item
                            .get("content")
                            .and_then(Value::as_str)
                            .or_else(|| item.get("text").and_then(Value::as_str))?;
                        let content = clean_limit(content, 300);
                        if content.is_empty() {
                            return None;
                        }
                        Some(HandoffPlanEntry {
                            status: item
                                .get("status")
                                .and_then(Value::as_str)
                                .unwrap_or("pending")
                                .to_owned(),
                            content,
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if entries.is_empty()
            && let Some(content) = plan.get("content").and_then(Value::as_str)
        {
            let content = clean_limit(content, 900);
            if !content.is_empty() {
                entries.push(HandoffPlanEntry {
                    status: "snapshot".to_owned(),
                    content,
                });
            }
        }
        entries.truncate(12);
        self.active_plan = entries;
    }

    fn apply_worker_message(&mut self, update: &Value) {
        if update.get("sessionUpdate").and_then(Value::as_str) != Some("session_message") {
            return;
        }
        let Some(text) = message_text(update) else {
            return;
        };
        let sender = update
            .get("senderSessionId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if update.get("recipientSessionId").and_then(Value::as_str)
            == update.get("parent_session_id").and_then(Value::as_str)
        {
            self.flush_agent();
            let worker = update
                .get("worker_name")
                .and_then(Value::as_str)
                .unwrap_or("worker");
            push_bounded_vec(
                &mut self.recent_agent_messages,
                clean(&format!("Worker {worker}: {}", first_line(&text))),
            );
            if !sender.is_empty() && self.worker_reports.len() < WORKER_REPORT_LIMIT {
                self.worker_reports.insert(sender, clean_limit(&text, 800));
            }
        }
    }

    fn apply_subagent_update(&mut self, update: &Value) {
        if update.get("sessionUpdate").and_then(Value::as_str) != Some("subagent_update") {
            return;
        }
        let state = update.get("state");
        let lifecycle = state
            .and_then(|value| value.get("state"))
            .and_then(Value::as_str);
        let stop_reason = state
            .and_then(|value| value.get("stopReason"))
            .and_then(Value::as_str)
            .or_else(|| update.get("stopReason").and_then(Value::as_str));
        if lifecycle != Some("idle") || stop_reason.is_none() {
            return;
        }
        let handle = update
            .get("sessionId")
            .and_then(Value::as_str)
            .or_else(|| update.get("subagentId").and_then(Value::as_str))
            .unwrap_or_default()
            .to_owned();
        let summary = self.worker_reports.remove(&handle).unwrap_or_default();
        if summary.is_empty() {
            return;
        }
        let worker = update
            .get("title")
            .and_then(Value::as_str)
            .or_else(|| update.get("worker_name").and_then(Value::as_str))
            .unwrap_or("worker")
            .to_owned();
        let status = stop_reason.unwrap_or("completed").to_owned();
        if self
            .worker_outcomes
            .iter()
            .any(|outcome| outcome.worker == worker && outcome.summary == summary)
        {
            return;
        }
        push_bounded_item(
            &mut self.worker_outcomes,
            WORKER_OUTCOME_LIMIT,
            HandoffWorkerOutcome {
                worker,
                status,
                summary,
            },
        );
    }

    fn apply_tool_update(&mut self, update: &Value, origin: Option<&str>) {
        if !matches!(
            update.get("sessionUpdate").and_then(Value::as_str),
            Some("tool_call" | "tool_call_update")
        ) {
            return;
        }
        let key = tool_call_key(update);
        let mut state = key
            .as_deref()
            .and_then(|key| self.active_tools.remove(key))
            .unwrap_or_default();
        state.merge(update);
        if state.paths.len() > 8 {
            state.paths.truncate(8);
        }
        self.record_touched_files(&state, origin);
        let status = update
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("running")
            .to_owned();
        let terminal = matches!(
            status.as_str(),
            "completed" | "done" | "ok" | "failed" | "error" | "cancelled"
        );
        if matches!(status.as_str(), "failed" | "error") {
            let detail = error_text(update).unwrap_or_else(|| "failed".to_owned());
            self.push_error(HandoffError {
                source: state
                    .title
                    .clone()
                    .unwrap_or_else(|| "tool".to_owned()),
                kind: state.kind.clone(),
                paths: state.paths.clone(),
                error: detail.clone(),
                origin: origin.map(str::to_owned),
            });
        }
        if terminal && is_verification_tool(&state) {
            self.push_verification(HandoffVerification {
                tool: state
                    .title
                    .clone()
                    .unwrap_or_else(|| "tool".to_owned()),
                status: status.clone(),
                target: state.target.clone(),
                detail: if matches!(status.as_str(), "failed" | "error") {
                    error_text(update)
                } else {
                    None
                },
                exit_code: exit_code(update),
            });
        }
        if !terminal
            && let Some(key) = key
        {
            if self.active_tools.len() >= ACTIVE_TOOL_LIMIT
                && let Some(oldest) = self.active_tools.keys().next().cloned()
            {
                self.active_tools.remove(&oldest);
            }
            self.active_tools.insert(key, state);
        }
    }

    fn record_touched_files(&mut self, state: &ToolCallState, origin: Option<&str>) {
        if state.paths.is_empty() {
            return;
        }
        let action = tool_action(state);
        for path in &state.paths {
            if self.touched_files.iter().any(|file| {
                file.path == *path && file.action == action && file.origin.as_deref() == origin
            }) {
                continue;
            }
            push_bounded_item(
                &mut self.touched_files,
                TOUCHED_FILE_LIMIT,
                HandoffTouchedFile {
                    path: path.clone(),
                    action: action.to_owned(),
                    origin: origin.map(str::to_owned),
                },
            );
        }
    }

    fn push_error(&mut self, error: HandoffError) {
        if error.error.trim().is_empty() {
            return;
        }
        if let Some(existing) = self.open_errors.iter_mut().find(|existing| {
            existing.source == error.source
                && existing.error == error.error
                && existing.origin == error.origin
        }) {
            if existing.kind.is_none() {
                existing.kind = error.kind;
            }
            for path in error.paths {
                if !existing.paths.contains(&path) {
                    existing.paths.push(path);
                }
            }
            return;
        }
        push_bounded_item(&mut self.open_errors, OPEN_ERROR_LIMIT, error);
    }

    fn push_verification(&mut self, verification: HandoffVerification) {
        if self.verification.iter().any(|existing| {
            existing.tool == verification.tool
                && existing.status == verification.status
                && existing.target == verification.target
                && existing.detail == verification.detail
                && existing.exit_code == verification.exit_code
        }) {
            return;
        }
        push_bounded_item(&mut self.verification, VERIFICATION_LIMIT, verification);
    }
}

impl ToolCallState {
    fn merge(&mut self, update: &Value) {
        if let Some(title) = update
            .get("title")
            .and_then(Value::as_str)
            .or_else(|| update.get("name").and_then(Value::as_str))
            .filter(|title| !title.trim().is_empty())
        {
            self.title = Some(clean_limit(title, 120));
        }
        if let Some(kind) = update
            .get("kind")
            .and_then(Value::as_str)
            .filter(|kind| !kind.trim().is_empty())
        {
            self.kind = Some(kind.to_owned());
        }
        for path in extract_paths(update) {
            if !self.paths.contains(&path) {
                self.paths.push(path);
            }
        }
        if self.target.is_none() {
            self.target = extract_target(update);
        }
    }
}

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
    clean_limit(text, 800)
}

fn clean_limit(text: &str, limit: usize) -> String {
    let cleaned = redact_secrets(text)
        .chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .take(limit)
        .collect::<String>();
    cleaned.trim().to_owned()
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

fn message_text(update: &Value) -> Option<String> {
    let content = update.get("content")?;
    if let Some(parts) = content.as_array() {
        let text = parts
            .iter()
            .filter_map(|part| part.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("");
        return (!text.is_empty()).then_some(text);
    }
    content
        .get("text")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or(text)
}

fn clean_answer(answer: &QuestionAnswerSummary) -> QuestionAnswerSummary {
    QuestionAnswerSummary {
        question: clean_limit(&answer.question, 160),
        answer: clean_limit(&answer.answer, 240),
        note: answer
            .note
            .as_deref()
            .map(|note| clean_limit(note, 160))
            .filter(|note| !note.is_empty()),
    }
}

fn tool_call_key(update: &Value) -> Option<String> {
    update
        .get("toolCallId")
        .or_else(|| update.get("tool_call_id"))
        .or_else(|| update.get("id"))
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
}

fn extract_paths(update: &Value) -> Vec<String> {
    let mut paths = Vec::new();
    if let Some(locations) = update.get("locations").and_then(Value::as_array) {
        for location in locations {
            let path = location
                .get("path")
                .and_then(Value::as_str)
                .or_else(|| location.get("uri").and_then(Value::as_str));
            if let Some(path) = path {
                push_path(&mut paths, path);
            }
        }
    }
    if let Some(content) = update.get("content").and_then(Value::as_array) {
        for item in content {
            scan_path_value(item, &mut paths, 0);
        }
    }
    for key in ["rawInput", "input"] {
        if let Some(input) = update.get(key) {
            scan_path_value(input, &mut paths, 0);
        }
    }
    paths
}

fn scan_path_value(value: &Value, paths: &mut Vec<String>, depth: u8) {
    if depth > 4 {
        return;
    }
    if let Some(items) = value.as_array() {
        for item in items {
            scan_path_value(item, paths, depth + 1);
        }
        return;
    }
    let Some(object) = value.as_object() else {
        return;
    };
    for (key, nested) in object {
        if is_path_key(key) {
            collect_path_value(nested, paths, depth + 1);
        } else {
            scan_path_value(nested, paths, depth + 1);
        }
    }
}

fn collect_path_value(value: &Value, paths: &mut Vec<String>, depth: u8) {
    if depth > 4 {
        return;
    }
    if let Some(path) = value.as_str() {
        push_path(paths, path);
        return;
    }
    if let Some(items) = value.as_array() {
        for item in items {
            collect_path_value(item, paths, depth + 1);
        }
        return;
    }
    scan_path_value(value, paths, depth);
}

fn is_path_key(key: &str) -> bool {
    matches!(
        key,
        "path" | "paths" | "file_path" | "filePath" | "file" | "files" | "filename" | "target_file"
    )
}

fn push_path(paths: &mut Vec<String>, path: &str) {
    let path = path.strip_prefix("file://").unwrap_or(path);
    let path = clean_limit(path, 240);
    if !path.is_empty() && !paths.contains(&path) {
        paths.push(path);
    }
}

fn extract_target(update: &Value) -> Option<String> {
    let input = update.get("rawInput").or_else(|| update.get("input"))?;
    for key in ["command", "cmd", "script"] {
        if let Some(command) = input.get(key).and_then(Value::as_str) {
            let command = compact_text(command, 180);
            if !command.is_empty() {
                return Some(command);
            }
        }
    }
    None
}

fn tool_action(state: &ToolCallState) -> &'static str {
    let kind = state.kind.as_deref().unwrap_or_default().to_ascii_lowercase();
    let title = state
        .title
        .as_deref()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if kind.contains("create") || title.contains("create") {
        "created"
    } else if kind.contains("edit") || kind.contains("write") || title.contains("write") {
        "edited"
    } else if kind.contains("delete") || title.contains("delete") {
        "deleted"
    } else if kind.contains("move") || title.contains("move") {
        "moved"
    } else if kind.contains("execute") || kind.contains("command") {
        "executed"
    } else if kind.contains("search") || title.contains("search") {
        "searched"
    } else if kind.contains("fetch") || title.contains("fetch") {
        "fetched"
    } else {
        "read"
    }
}

fn is_verification_tool(state: &ToolCallState) -> bool {
    let kind = state.kind.as_deref().unwrap_or_default().to_ascii_lowercase();
    let text = format!(
        "{} {}",
        state.title.as_deref().unwrap_or_default(),
        state.target.as_deref().unwrap_or_default()
    )
    .to_ascii_lowercase();
    let marker = [
        "test",
        "build",
        "check",
        "lint",
        "clippy",
        "fmt",
        "format",
        "verify",
        "typecheck",
        "tsc",
        "pytest",
        "playwright",
        "nextest",
    ]
    .iter()
    .any(|needle| text.contains(needle));
    kind.contains("execute") && marker
}

fn error_text(update: &Value) -> Option<String> {
    let keys = ["error", "message", "stderr", "output", "text", "details"];
    for field in ["rawOutput", "error", "content", "message", "details"] {
        if let Some(value) = update.get(field)
            && let Some(text) = keyed_text(value, &keys, 0)
        {
            let text = compact_text(&text, 240);
            if !text.is_empty() {
                return Some(text);
            }
        }
    }
    None
}

fn keyed_text(value: &Value, keys: &[&str], depth: u8) -> Option<String> {
    if depth > 4 {
        return None;
    }
    if let Some(text) = value.as_str() {
        return Some(text.to_owned());
    }
    if let Some(items) = value.as_array() {
        for item in items {
            if let Some(text) = keyed_text(item, keys, depth + 1) {
                return Some(text);
            }
        }
        return None;
    }
    let object = value.as_object()?;
    for key in keys {
        let Some(nested) = object.get(*key) else {
            continue;
        };
        if let Some(text) = nested.as_str()
            && !text.trim().is_empty()
        {
            return Some(text.to_owned());
        }
        if let Some(text) = keyed_text(nested, keys, depth + 1) {
            return Some(text);
        }
    }
    None
}

fn compact_text(text: &str, limit: usize) -> String {
    clean_limit(&text.split_whitespace().collect::<Vec<_>>().join(" "), limit)
}

fn exit_code(update: &Value) -> Option<i64> {
    update
        .get("rawOutput")
        .and_then(|output| output.get("exitCode"))
        .or_else(|| update.get("exitCode"))
        .or_else(|| update.get("exit_code"))
        .and_then(Value::as_i64)
}
