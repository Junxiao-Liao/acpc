use serde_json::Value;

use std::time::Instant;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::state::{TranscriptItem, TuiState};
use crate::tui_app::state_updates::message_text;
use crate::tui_app::worker_transcript_rows::{
    already_reported_since_dispatch, dispatch_prefix, flush_worker_streaming,
    mirror_worker_stream_row,
};
use crate::tui_app::worker_tree::{
    WorkerKey, WorkerNode, WorkerTextKind, beginning_of_text, end_of_text, first_nonempty_line,
    worker_error_detail, worker_failure_detail_from_report, worker_key,
};
use crate::worker_status::{WorkerStatus, awaited_slot};

pub(crate) fn apply_worker_snapshot(state: &mut TuiState, scope: &str, update: &Value, live: bool) {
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
    let is_new = !state.streaming.workers.contains_key(&key);
    let node = state
        .streaming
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
    node.awaited_slot = update.get("state").and_then(awaited_slot);
    if let Some(elapsed_ms) = update.get("elapsed_ms").and_then(Value::as_u64) {
        node.elapsed_ms = Some(elapsed_ms);
    }
    if node.status.terminal() {
        node.current_tool.clear();
    }
    let node_terminal_transition = !was_finished && node.status.terminal();
    if live {
        if node.status == WorkerStatus::Running && (node.started_at.is_none() || was_finished) {
            node.started_at = Some(Instant::now());
            node.finished_at = None;
        }
        if node.status.terminal() && node.finished_at.is_none() {
            node.finished_at = Some(Instant::now());
        }
    }
    let in_transcript = !state.is_research_agent(child_id);
    if is_new && in_transcript {
        state
            .streaming
            .transcript
            .push(TranscriptItem::WorkerAnchor(child_id.to_owned()));
    }
    if node_terminal_transition {
        flush_worker_streaming(state, child_id);
        if in_transcript {
            push_worker_finished_row(state, &key, child_id);
        }
    }
    state.bump_transcript();
}

fn push_worker_finished_row(state: &mut TuiState, key: &WorkerKey, child_id: &str) {
    let Some(node) = state.streaming.workers.get(key) else {
        return;
    };
    let actor = if node.name.is_empty() {
        child_id
    } else {
        node.name.as_str()
    };
    let label = node.status.label();
    let error = first_nonempty_line(&worker_error_detail(node));
    let outcome = if error.is_empty() {
        node.stop_reason
            .clone()
            .filter(|reason| node.status != WorkerStatus::Done && reason.as_str() != &*label)
            .unwrap_or_default()
    } else if node.report.contains(&error) {
        String::new()
    } else {
        error
    };
    let row = [format!("{actor} {label}"), node.elapsed_label(), outcome]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    state.streaming.transcript.push(TranscriptItem::System(row));
}

pub(crate) fn important_notice_text(update: &Value) -> Option<String> {
    let trimmed_text = |field: &str| {
        update
            .get(field)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
    };
    if trimmed_text("severity") == Some("info") {
        return None;
    }
    match (trimmed_text("title"), trimmed_text("description")) {
        (Some(title), Some(description)) => Some(
            t!(
                app::NOTICE_WITH_DETAIL,
                title = title,
                description = description
            )
            .into_owned(),
        ),
        (Some(title), None) => Some(title.to_owned()),
        (None, _) => trimmed_text("message").map(str::to_owned),
    }
}

pub(crate) fn apply_worker_notice(state: &mut TuiState, session_id: &str, update: &Value) {
    let Some(text) = important_notice_text(update) else {
        return;
    };
    let Some(key) = state.worker_key_for_session(session_id) else {
        return;
    };
    let Some(node) = state.streaming.workers.get_mut(&key) else {
        return;
    };
    let text = beginning_of_text(&text);
    let warning = update
        .get("severity")
        .and_then(Value::as_str)
        .is_some_and(|severity| severity.eq_ignore_ascii_case("warning"));
    if warning {
        node.warning = text.clone();
    } else {
        node.error = text.clone();
    }
    let actor = if node.name.is_empty() {
        session_id.to_owned()
    } else {
        node.name.clone()
    };
    let row = if warning {
        t!(
            app::WORKER_WARNING_NOTICE,
            actor = actor.as_str(),
            message = text.as_str()
        )
        .into_owned()
    } else {
        t!(
            app::WORKER_ERROR_NOTICE,
            actor = actor.as_str(),
            message = text.as_str()
        )
        .into_owned()
    };
    let duplicate = state
        .streaming
        .transcript
        .iter()
        .rev()
        .take(8)
        .any(|item| matches!(item, TranscriptItem::System(existing) if existing == &row));
    if !duplicate && !state.is_research_agent(session_id) {
        state.streaming.transcript.push(TranscriptItem::System(row));
    }
    state.bump_transcript();
}

pub(crate) fn apply_worker_session_message(state: &mut TuiState, scope: &str, update: &Value) {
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
    let terminal_stop_reason = update
        .get("terminalStopReason")
        .or_else(|| update.get("terminal_stop_reason"))
        .and_then(Value::as_str);
    let key = state
        .worker_key_for_session(worker_id)
        .unwrap_or_else(|| worker_key(parent, spawn_seq, worker_id));
    let node = state
        .streaming
        .workers
        .entry(key)
        .or_insert_with(|| WorkerNode::new(parent, spawn_seq, worker_id));
    apply_worker_metadata(node, update);
    let shown = if dispatched {
        beginning_of_text(&text)
    } else {
        end_of_text(&text)
    };
    node.push_message(dispatched, shown.clone());
    node.summary = first_nonempty_line(&text);
    if dispatched {
        node.task = shown.clone();
        node.report.clear();
        node.error.clear();
        node.warning.clear();
    } else {
        node.report = shown.clone();
        if terminal_stop_reason == Some("error") && node.error.is_empty() {
            node.error = beginning_of_text(&worker_failure_detail_from_report(&text, &node.name));
        }
    }
    let actor = node.name.clone();
    let actor = if actor.is_empty() {
        worker_id.to_owned()
    } else {
        actor
    };
    if state.is_research_agent(worker_id) {
        state.bump_transcript();
        return;
    }
    if dispatched {
        state
            .streaming
            .transcript
            .push(TranscriptItem::System(format!(
                "{}{shown}",
                dispatch_prefix(&actor)
            )));
    } else {
        flush_worker_streaming(state, worker_id);
        if !already_reported_since_dispatch(state, &actor, &text) {
            state.streaming.transcript.push(TranscriptItem::Assistant {
                text: shown,
                actor: Some(actor),
            });
        }
    }
    state.bump_transcript();
}

pub(crate) fn apply_worker_stream_update(state: &mut TuiState, session_id: &str, update: &Value) {
    let Some(key) = state.worker_key_for_session(session_id) else {
        return;
    };
    if !state.streaming.workers.contains_key(&key) {
        return;
    }
    let kind = update
        .get("sessionUpdate")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    if let Some(node) = state.streaming.workers.get_mut(&key) {
        apply_worker_metadata(node, update);
        match kind.as_str() {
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
                    node.push_text_activity(
                        WorkerTextKind::Output,
                        id,
                        &text,
                        kind == "agent_message",
                    );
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
                    .map_or_else(|| t!(app::TOOL_FALLBACK).into_owned(), str::to_owned);
                let status = update
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("running");
                let removed = status == "deleted"
                    || update.get("deleted").and_then(Value::as_bool) == Some(true);
                if removed {
                    node.remove_tool(call_id);
                } else {
                    node.upsert_tool(call_id, &title, status);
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
    }
    mirror_worker_stream_row(state, session_id, &kind, update);
    state.bump_transcript();
}

pub(crate) fn apply_worker_metadata(node: &mut WorkerNode, update: &Value) {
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

pub(crate) fn apply_worker_controls(state: &mut TuiState, session_id: &str, update: &Value) {
    let Some(key) = state.worker_key_for_session(session_id) else {
        return;
    };
    let Some(node) = state.streaming.workers.get_mut(&key) else {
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

pub(crate) fn apply_worker_usage(state: &mut TuiState, session_id: &str, update: &Value) {
    let Some(key) = state.worker_key_for_session(session_id) else {
        return;
    };
    let Some(node) = state.streaming.workers.get_mut(&key) else {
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
