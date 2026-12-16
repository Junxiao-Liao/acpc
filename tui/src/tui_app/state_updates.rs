use serde_json::Value;

use crate::tui_app::state::{TranscriptItem, TuiState, WorkerCard};

pub fn apply_agent_update(state: &mut TuiState, update: &Value) {
    let kind = update
        .get("sessionUpdate")
        .and_then(Value::as_str)
        .unwrap_or("");
    match kind {
        "agent_thought_chunk" | "agent_thought" => {
            if let Some(text) = update
                .get("content")
                .and_then(|v| v.get("text"))
                .and_then(Value::as_str)
            {
                if kind == "agent_thought_chunk" {
                    state.streaming_thought.push_str(text);
                } else {
                    state.streaming_thought = text.to_owned();
                }
                state.bump_transcript();
            }
        }
        "agent_message_chunk" | "agent_message" => {
            if !state.streaming_thought.is_empty() {
                let thought = std::mem::take(&mut state.streaming_thought);
                state.transcript.push(TranscriptItem::Thought(thought));
                state.bump_transcript();
            }
            let message_id = update
                .get("messageId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            if kind == "agent_message_chunk" {
                if let Some(text) = update
                    .get("content")
                    .and_then(|v| v.get("text"))
                    .and_then(Value::as_str)
                {
                    append_message_chunk(state, &message_id, text);
                }
            } else {
                apply_full_message(state, &message_id, update.get("content"));
            }
        }
        "tool_call" | "tool_call_update" => {
            let call_id = update
                .get("toolCallId")
                .or_else(|| update.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let title = update
                .get("title")
                .or_else(|| update.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("tool")
                .to_owned();
            let status = update
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("running")
                .to_owned();
            state.flush_streaming();
            let removed =
                status == "deleted" || update.get("deleted").and_then(Value::as_bool) == Some(true);
            if removed && !call_id.is_empty() {
                state.transcript.retain(|item| {
                        !matches!(item, TranscriptItem::Tool { call_id: id, .. } if id == &call_id)
                    });
                state.bump_transcript();
                return;
            }
            let binding_start = state.binding_start_index.min(state.transcript.len());
            if !call_id.is_empty() && let Some(TranscriptItem::Tool {
                title: existing_title,
                status: existing_status,
                ..
            }) = state.transcript[binding_start..].iter_mut().rev().find(
                |item| matches!(item, TranscriptItem::Tool { call_id: id, .. } if id == &call_id),
            ) {
                if title != "tool" {
                    *existing_title = title;
                }
                *existing_status = status;
                state.bump_transcript();
                return;
            }
            state.transcript.push(TranscriptItem::Tool {
                call_id,
                title,
                status,
            });
            state.bump_transcript();
        }
        "usage_update" => {
            update_usage_summary(state, update);
        }
        _ => {}
    }
}

pub fn apply_orchestration_update(state: &mut TuiState, session_id: &str, update: &Value) {
    let kind = update
        .get("sessionUpdate")
        .and_then(Value::as_str)
        .unwrap_or("");
    match kind {
        "subagent_update" => {
            state.show_workers_pane = true;
            let id = update
                .get("sessionId")
                .or_else(|| update.get("subagentId"))
                .or_else(|| update.get("worker"))
                .and_then(Value::as_str)
                .unwrap_or(session_id)
                .to_owned();
            let title = update
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or(&id)
                .to_owned();
            let status = update
                .get("state")
                .and_then(|s| s.get("state"))
                .or_else(|| update.get("status"))
                .and_then(Value::as_str)
                .unwrap_or("running")
                .to_owned();
            let summary = update
                .get("summary")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let existing_summary = state
                .workers
                .get(&id)
                .map(|card| card.summary.clone())
                .unwrap_or_default();
            state.workers.insert(
                id,
                WorkerCard {
                    title,
                    status,
                    summary: if summary.is_empty() {
                        existing_summary
                    } else {
                        summary
                    },
                },
            );
        }
        "session_message" => {
            state.show_workers_pane = true;
            let recipient = update
                .get("recipientSessionId")
                .and_then(Value::as_str)
                .unwrap_or(session_id);
            let sender = update
                .get("senderSessionId")
                .and_then(Value::as_str)
                .unwrap_or(session_id);
            let target_id = if state.workers.contains_key(sender) {
                sender
            } else {
                recipient
            };
            let text = update
                .get("content")
                .and_then(|value| {
                    value
                        .as_array()
                        .and_then(|arr| arr.first())
                        .and_then(|item| item.get("text"))
                        .or_else(|| value.get("text"))
                })
                .and_then(Value::as_str);
            if let Some(text) = text {
                let entry = state
                    .workers
                    .entry(target_id.to_owned())
                    .or_insert_with(|| WorkerCard {
                        title: target_id.to_owned(),
                        status: "active".to_owned(),
                        summary: String::new(),
                    });
                entry.summary = text.chars().take(120).collect();
            }
        }
        "usage_update" => {
            if is_lead_scoped(state, session_id, update) {
                update_usage_summary(state, update);
            }
        }
        "available_commands_update" | "current_model_update" | "config_option_update" => {
            if is_lead_scoped(state, session_id, update) {
                state.controls.apply_session_update(update);
            }
        }
        "agent_message_chunk"
        | "agent_message"
        | "agent_thought_chunk"
        | "agent_thought"
        | "tool_call"
        | "tool_call_update"
            if is_lead_scoped(state, session_id, update) =>
        {
            apply_agent_update(state, update);
        }
        _ => {}
    }
}

fn is_lead_scoped(state: &TuiState, session_id: &str, update: &Value) -> bool {
    if let Some(tier) = update.get("tier").and_then(Value::as_str) {
        return tier == "lead";
    }
    state
        .logical_session_id
        .is_some_and(|id| id.to_string() == session_id)
}

fn append_message_chunk(state: &mut TuiState, message_id: &str, text: &str) {
    if text.is_empty() {
        return;
    }
    if state.streaming_message_id.as_deref() == Some(message_id) {
        state.streaming_assistant.push_str(text);
        state.bump_transcript();
        return;
    }
    if !state.streaming_assistant.is_empty() {
        state.flush_streaming();
    }
    if !message_id.is_empty()
        && let Some(index) = state.message_positions.get(message_id).copied()
        && let Some(TranscriptItem::Assistant(existing)) = state.transcript.get_mut(index)
    {
        existing.push_str(text);
        state.bump_transcript();
        return;
    }
    state.streaming_message_id = Some(message_id.to_owned());
    state.streaming_assistant.push_str(text);
    state.bump_transcript();
}

fn apply_full_message(state: &mut TuiState, message_id: &str, content: Option<&Value>) {
    if matches!(content, Some(Value::Null)) {
        if state.streaming_message_id.as_deref() == Some(message_id) {
            state.streaming_message_id = None;
            state.streaming_assistant.clear();
        }
        if !message_id.is_empty()
            && let Some(index) = state.message_positions.get(message_id).copied()
        {
            state.remove_transcript_item(index);
        }
        state.bump_transcript();
        return;
    }
    let Some(text) = content.and_then(message_text) else {
        return;
    };
    if state.streaming_message_id.as_deref() == Some(message_id) {
        state.streaming_assistant = text.clone();
        state.bump_transcript();
        return;
    }
    if !message_id.is_empty()
        && let Some(index) = state.message_positions.get(message_id).copied()
        && let Some(item) = state.transcript.get_mut(index)
    {
        *item = TranscriptItem::Assistant(text);
        state.bump_transcript();
        return;
    }
    if !state.streaming_assistant.is_empty() {
        state.flush_streaming();
    }
    let index = state.transcript.len();
    state.transcript.push(TranscriptItem::Assistant(text));
    if !message_id.is_empty() {
        state.message_positions.insert(message_id.to_owned(), index);
    }
    state.bump_transcript();
}

fn message_text(content: &Value) -> Option<String> {
    if let Some(text) = content.get("text").and_then(Value::as_str) {
        return Some(text.to_owned());
    }
    let items = content.as_array()?;
    let mut text = String::new();
    for item in items {
        if let Some(part) = item.get("text").and_then(Value::as_str) {
            text.push_str(part);
        } else if let Some(part) = item
            .get("content")
            .and_then(|nested| nested.get("text"))
            .and_then(Value::as_str)
        {
            text.push_str(part);
        }
    }
    Some(text)
}

fn update_usage_summary(state: &mut TuiState, update: &Value) {
    let used = update.get("used").and_then(Value::as_u64);
    let size = update.get("size").and_then(Value::as_u64);
    let cost = update.get("cost").and_then(|value| {
        let amount = value.get("amount").and_then(Value::as_f64)?;
        let currency = value
            .get("currency")
            .and_then(Value::as_str)
            .unwrap_or("USD");
        Some(format!("{amount:.4} {currency}"))
    });
    let mut parts = Vec::new();
    if let (Some(used), Some(size)) = (used, size) {
        parts.push(format!("ctx {used}/{size}"));
    } else if let Some(used) = used {
        parts.push(format!("ctx {used}"));
    }
    if let Some(cost) = cost {
        parts.push(cost);
    }
    if !parts.is_empty() {
        state.usage_summary = parts.join(" · ");
    }
}
