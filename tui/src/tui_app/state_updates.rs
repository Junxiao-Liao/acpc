use serde_json::Value;

use std::time::Instant;

use crate::tui_app::state::{TranscriptItem, TuiState};
use crate::tui_app::worker_tree::{
    WorkerNode, WorkerStatus, WorkerTextKind, bounded_text, first_nonempty_line, worker_key,
};

use crate::tui_app::worker_display::active_actor_label;

pub fn apply_agent_update(state: &mut TuiState, update: &Value) {
    let kind = update
        .get("sessionUpdate")
        .and_then(Value::as_str)
        .unwrap_or("");
    match kind {
        "agent_thought_chunk" | "agent_thought" => {
            if let Some(text) = update.get("content").and_then(message_text) {
                if state.streaming_actor.is_none() {
                    state.streaming_actor = active_actor_label(state);
                }
                if kind == "agent_thought_chunk" {
                    state.streaming_thought.push_str(&text);
                } else {
                    state.streaming_thought = text;
                }
                state.bump_transcript();
            }
        }
        "agent_message_chunk" | "agent_message" => {
            if !state.streaming_thought.is_empty() {
                let thought = std::mem::take(&mut state.streaming_thought);
                let actor = state
                    .streaming_actor
                    .clone()
                    .or_else(|| active_actor_label(state));
                state.transcript.push(TranscriptItem::Thought {
                    text: thought,
                    actor,
                });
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
                actor: active_actor_label(state),
            });
            state.bump_transcript();
        }
        "usage_update" => {
            update_usage_summary(state, update);
        }
        _ => {}
    }
}

pub fn apply_orchestration_update(
    state: &mut TuiState,
    session_id: &str,
    update: &Value,
    live: bool,
) {
    let kind = update
        .get("sessionUpdate")
        .and_then(Value::as_str)
        .unwrap_or("");
    match kind {
        "subagent_update" => apply_worker_snapshot(state, session_id, update, live),
        "session_message" => apply_worker_session_message(state, session_id, update),
        "usage_update" => {
            if is_lead_scoped(state, session_id) {
                update_usage_summary(state, update);
            } else {
                apply_worker_usage(state, session_id, update);
            }
        }
        "available_commands_update"
        | "current_model_update"
        | "current_mode_update"
        | "config_option_update" => {
            if is_lead_scoped(state, session_id) {
                state.controls.apply_session_update(update);
            } else {
                apply_worker_controls(state, session_id, update);
            }
        }
        "agent_message_chunk"
        | "agent_message"
        | "agent_thought_chunk"
        | "agent_thought"
        | "tool_call"
        | "tool_call_update"
        | "plan_update" => {
            if is_lead_scoped(state, session_id) {
                apply_agent_update(state, update);
            } else {
                apply_worker_stream_update(state, session_id, update);
            }
        }
        _ => {}
    }
}

fn apply_worker_snapshot(state: &mut TuiState, scope: &str, update: &Value, live: bool) {
    let Some(child_id) = update
        .get("sessionId")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
    else {
        return;
    };
    let existing_key = state.worker_key_for_session(child_id);
    let parent = update
        .get("parent_session_id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| existing_key.as_ref().map(|key| key.0.clone()))
        .unwrap_or_else(|| scope.to_owned());
    let spawn_seq = update
        .get("spawn_seq")
        .and_then(Value::as_u64)
        .or_else(|| existing_key.as_ref().map(|key| key.1))
        .unwrap_or(0);
    let key = existing_key.unwrap_or_else(|| worker_key(&parent, spawn_seq, child_id));
    let is_new = !state.workers.contains_key(&key);
    let node = state
        .workers
        .entry(key.clone())
        .or_insert_with(|| WorkerNode::new(&parent, spawn_seq, child_id));
    node.parent_session_id = parent;
    node.spawn_seq = spawn_seq;
    apply_worker_metadata(node, update);
    let state_name = update
        .get("state")
        .and_then(|value| value.get("state"))
        .or_else(|| update.get("status"))
        .and_then(Value::as_str)
        .unwrap_or("running");
    let stop_reason = update
        .get("state")
        .and_then(|value| value.get("stopReason"))
        .or_else(|| update.get("stopReason"))
        .and_then(Value::as_str);
    let was_finished = node.status.terminal() || node.finished_at.is_some();
    node.status = WorkerStatus::from_state(state_name, stop_reason);
    node.stop_reason = stop_reason.map(str::to_owned);
    if node.status.terminal() {
        node.current_tool.clear();
    }
    if live {
        if node.status == WorkerStatus::Running && (node.started_at.is_none() || was_finished) {
            node.started_at = Some(Instant::now());
            node.finished_at = None;
        }
        if node.status.terminal() && node.finished_at.is_none() {
            node.finished_at = Some(Instant::now());
        }
    }
    if is_new {
        state
            .transcript
            .push(TranscriptItem::WorkerAnchor(child_id.to_owned()));
        if !state.show_workers_pane {
            state.show_workers_pane = true;
            state.workers_auto = true;
        }
    }
    if live
        && matches!(node.status, WorkerStatus::Failed | WorkerStatus::Cancelled)
        && !state.show_workers_pane
    {
        state.show_workers_pane = true;
        state.workers_auto = true;
    }
    state.note_worker_terminal_state();
    state.bump_transcript();
}

fn apply_worker_session_message(state: &mut TuiState, scope: &str, update: &Value) {
    let parent = update
        .get("parent_session_id")
        .and_then(Value::as_str)
        .unwrap_or(scope);
    let sender = update
        .get("senderSessionId")
        .and_then(Value::as_str)
        .unwrap_or("");
    let recipient = update
        .get("recipientSessionId")
        .and_then(Value::as_str)
        .unwrap_or("");
    let (worker_id, dispatched) = if sender == parent && !recipient.is_empty() {
        (recipient, true)
    } else if recipient == parent && !sender.is_empty() {
        (sender, false)
    } else if state.worker_key_for_session(recipient).is_some() {
        (recipient, true)
    } else if state.worker_key_for_session(sender).is_some() {
        (sender, false)
    } else {
        return;
    };
    let Some(text) = update.get("content").and_then(message_text) else {
        return;
    };
    let spawn_seq = update.get("spawn_seq").and_then(Value::as_u64).unwrap_or(0);
    let key = state
        .worker_key_for_session(worker_id)
        .unwrap_or_else(|| worker_key(parent, spawn_seq, worker_id));
    let is_new = !state.workers.contains_key(&key);
    let node = state
        .workers
        .entry(key)
        .or_insert_with(|| WorkerNode::new(parent, spawn_seq, worker_id));
    apply_worker_metadata(node, update);
    let bounded = bounded_text(&text);
    node.push_message(dispatched, &bounded);
    if dispatched {
        node.task = bounded.clone();
        node.report.clear();
        node.summary = first_nonempty_line(&bounded);
    } else {
        node.report = bounded.clone();
        node.summary = first_nonempty_line(&bounded);
    }
    if is_new && !state.show_workers_pane {
        state.show_workers_pane = true;
        state.workers_auto = true;
    }
    state.bump_transcript();
}

fn apply_worker_stream_update(state: &mut TuiState, session_id: &str, update: &Value) {
    let Some(key) = state.worker_key_for_session(session_id) else {
        return;
    };
    let Some(node) = state.workers.get_mut(&key) else {
        return;
    };
    apply_worker_metadata(node, update);
    let kind = update
        .get("sessionUpdate")
        .and_then(Value::as_str)
        .unwrap_or("");
    match kind {
        "agent_thought_chunk" | "agent_thought" => {
            if let Some(text) = update.get("content").and_then(message_text) {
                let id = update
                    .get("messageId")
                    .and_then(Value::as_str)
                    .unwrap_or("thought");
                node.push_text_activity(
                    WorkerTextKind::Thought,
                    id,
                    &text,
                    kind == "agent_thought",
                );
            }
        }
        "agent_message_chunk" | "agent_message" => {
            let id = update
                .get("messageId")
                .and_then(Value::as_str)
                .unwrap_or("message");
            if matches!(update.get("content"), Some(Value::Null)) {
                node.remove_text_activity(WorkerTextKind::Output, id);
            } else if let Some(text) = update.get("content").and_then(message_text) {
                node.push_text_activity(WorkerTextKind::Output, id, &text, kind == "agent_message");
            }
        }
        "tool_call" | "tool_call_update" => {
            let call_id = update
                .get("toolCallId")
                .or_else(|| update.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let title = update
                .get("title")
                .or_else(|| update.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("tool");
            let status = update
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("running");
            let removed =
                status == "deleted" || update.get("deleted").and_then(Value::as_bool) == Some(true);
            if removed {
                node.remove_tool(call_id);
            } else {
                node.upsert_tool(call_id, title, status);
            }
        }
        "plan_update" => {
            if let Some(plan) = update.get("plan") {
                let markdown = plan.get("content").and_then(Value::as_str);
                let entries = plan.get("entries").and_then(Value::as_array);
                let text = if let Some(markdown) = markdown {
                    markdown.to_owned()
                } else if let Some(entries) = entries {
                    entries
                        .iter()
                        .filter_map(|entry| {
                            let content = entry.get("content").and_then(Value::as_str)?;
                            let status = entry
                                .get("status")
                                .and_then(Value::as_str)
                                .unwrap_or("pending");
                            Some(format!("{status}: {content}"))
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                } else {
                    String::new()
                };
                if !text.is_empty() {
                    node.push_text_activity(WorkerTextKind::Plan, "plan", &text, true);
                }
            }
        }
        _ => {}
    }
    state.bump_transcript();
}

fn apply_worker_metadata(node: &mut WorkerNode, update: &Value) {
    if let Some(tier) = update.get("tier").and_then(Value::as_str) {
        node.tier = tier.to_owned();
    }
    if let Some(name) = update
        .get("worker_name")
        .or_else(|| update.get("title"))
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
    {
        node.name = name.to_owned();
        node.title = name.to_owned();
    }
    if let Some(cwd) = update.get("cwd").and_then(Value::as_str) {
        node.cwd = cwd.to_owned();
    }
    if let Some(harness) = update
        .get("harness_id")
        .or_else(|| update.get("harness"))
        .and_then(Value::as_str)
    {
        node.harness_id = Some(harness.to_owned());
    }
    if let Some(model) = update
        .get("model_id")
        .or_else(|| update.get("model"))
        .and_then(Value::as_str)
    {
        node.model_id = Some(model.to_owned());
    }
    if let Some(effort) = update
        .get("effort")
        .or_else(|| update.get("thought_level"))
        .and_then(Value::as_str)
    {
        node.effort = Some(effort.to_owned());
    }
}

fn apply_worker_controls(state: &mut TuiState, session_id: &str, update: &Value) {
    let Some(key) = state.worker_key_for_session(session_id) else {
        return;
    };
    let Some(node) = state.workers.get_mut(&key) else {
        return;
    };
    apply_worker_metadata(node, update);
    if let Some(model) = update
        .get("currentModelId")
        .or_else(|| update.get("modelId"))
        .or_else(|| {
            update
                .get("models")
                .and_then(|models| models.get("currentModelId"))
        })
        .and_then(Value::as_str)
    {
        node.model_id = Some(model.to_owned());
    }
    if let Some(options) = update.get("configOptions").and_then(Value::as_array) {
        for option in options {
            let thought = option
                .get("category")
                .and_then(Value::as_str)
                .is_some_and(|category| category == "thought_level");
            if thought && let Some(value) = option.get("currentValue").and_then(Value::as_str) {
                node.effort = Some(value.to_owned());
            }
        }
    }
}

fn apply_worker_usage(state: &mut TuiState, session_id: &str, update: &Value) {
    let Some(key) = state.worker_key_for_session(session_id) else {
        return;
    };
    let Some(node) = state.workers.get_mut(&key) else {
        return;
    };
    apply_worker_metadata(node, update);
    node.usage.used = update.get("used").and_then(Value::as_u64);
    node.usage.size = update.get("size").and_then(Value::as_u64);
    match update.get("cost") {
        Some(Value::Null) | None => {
            node.usage.cost_amount = None;
            node.usage.cost_currency.clear();
        }
        Some(cost) => {
            node.usage.cost_amount = cost.get("amount").and_then(Value::as_f64);
            node.usage.cost_currency = cost
                .get("currency")
                .and_then(Value::as_str)
                .unwrap_or("USD")
                .to_owned();
        }
    }
    node.usage.partial_cost = update
        .get("partial_cost")
        .and_then(Value::as_bool)
        .unwrap_or(false);
}

fn is_lead_scoped(state: &TuiState, session_id: &str) -> bool {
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
        && let Some(TranscriptItem::Assistant { text: existing, .. }) =
            state.transcript.get_mut(index)
    {
        existing.push_str(text);
        state.bump_transcript();
        return;
    }
    state.streaming_message_id = Some(message_id.to_owned());
    state.streaming_actor = active_actor_label(state);
    state.streaming_assistant.push_str(text);
    state.bump_transcript();
}

fn apply_full_message(state: &mut TuiState, message_id: &str, content: Option<&Value>) {
    if matches!(content, Some(Value::Null)) {
        if state.streaming_message_id.as_deref() == Some(message_id) {
            state.streaming_message_id = None;
            state.streaming_assistant.clear();
            state.streaming_actor = None;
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
        && let Some(TranscriptItem::Assistant { text: existing, .. }) =
            state.transcript.get_mut(index)
    {
        *existing = text;
        state.bump_transcript();
        return;
    }
    if !state.streaming_assistant.is_empty() {
        state.flush_streaming();
    }
    let index = state.transcript.len();
    state.transcript.push(TranscriptItem::Assistant {
        text,
        actor: active_actor_label(state),
    });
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
    let partial_cost = update
        .get("partial_cost")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let cost = update.get("cost").and_then(|value| {
        let amount = value.get("amount").and_then(Value::as_f64)?;
        let currency = value
            .get("currency")
            .and_then(Value::as_str)
            .unwrap_or("USD");
        let partial = if partial_cost { "~" } else { "" };
        Some(format!("{partial}{amount:.4} {currency}"))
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
