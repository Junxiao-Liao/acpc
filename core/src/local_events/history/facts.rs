use acpc_protocol::events::{Event, SessionEvent};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct HandoffFacts {
    pub covered_head: i64,
    pub objective: Option<String>,
    pub recent_user_requests: Vec<String>,
    pub recent_agent_messages: Vec<String>,
    pub open_errors: Vec<String>,
    #[serde(default)]
    current_agent: String,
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
            Event::AgentUpdate { update } => {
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
                if tool_failed(update) {
                    push_bounded_vec(&mut self.open_errors, "A tool call failed".to_owned());
                }
            }
            Event::OrchestrationUpdate { update, .. } => {
                let tier = update.get("tier").and_then(Value::as_str);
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
                }
                if update.get("sessionUpdate").and_then(Value::as_str) == Some("session_message")
                    && update.get("recipientSessionId").and_then(Value::as_str)
                        == update.get("parent_session_id").and_then(Value::as_str)
                    && let Some(text) = message_text(update)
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
                }
                if tool_failed(update) {
                    let origin = update
                        .get("worker_name")
                        .and_then(Value::as_str)
                        .map(|worker| format!("Worker {worker} tool call failed"))
                        .unwrap_or_else(|| "A tool call failed".to_owned());
                    push_bounded_vec(&mut self.open_errors, origin);
                }
            }
            Event::PromptFinished { .. } | Event::PromptCancelled { .. } => self.flush_agent(),
            Event::PromptFailed { .. } => {
                self.flush_agent();
                push_bounded_vec(
                    &mut self.open_errors,
                    "The previous prompt failed".to_owned(),
                );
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
}

fn push_bounded_vec(queue: &mut Vec<String>, value: String) {
    if value.trim().is_empty() {
        return;
    }
    if queue.len() == 6 {
        queue.remove(0);
    }
    queue.push(value);
}

pub(crate) fn clean(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .take(800)
        .collect()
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

pub(crate) fn tool_failed(update: &Value) -> bool {
    matches!(
        update.get("sessionUpdate").and_then(Value::as_str),
        Some("tool_call" | "tool_call_update")
    ) && update.get("status").and_then(Value::as_str) == Some("failed")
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
