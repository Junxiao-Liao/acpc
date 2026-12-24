use super::{
    HandoffFacts, HandoffWorkerOutcome, Value, WORKER_OUTCOME_LIMIT, WORKER_REPORT_LIMIT, clean,
    clean_limit, push_bounded_item, push_bounded_vec,
};

impl HandoffFacts {
    pub(super) fn apply_worker_message(&mut self, update: &Value) {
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

    pub(super) fn apply_subagent_update(&mut self, update: &Value) {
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
