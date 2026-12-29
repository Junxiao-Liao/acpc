use serde_json::Value;

use std::time::Instant;

use crate::notice_text::notice_text;
use crate::tui_app::render_transcript::plan_text;
use crate::tui_app::state::{TranscriptItem, TuiState, Usage, WorkerReport, plan_steps};
use crate::tui_app::state_updates::{apply_tool_call, apply_tool_output, message_text};
use crate::tui_app::worker_tree::{
    WorkerNode, WorkerTextKind, first_nonempty_line, report_without_worker_name,
    without_control_characters, worker_key,
};
use crate::worker_status::{WorkerStatus, waits_for};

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
    let key = worker_key(&parent, spawn_seq, child_id);
    let is_new = existing_key.is_none();
    if let Some(old_key) = existing_key.filter(|old| old != &key) {
        if let Some(existing) = state.streaming.workers.remove(&old_key) {
            state
                .streaming
                .workers
                .entry(key.clone())
                .or_insert(existing);
        }
        if state.streaming.worker_selected.as_ref() == Some(&old_key) {
            state.streaming.worker_selected = Some(key.clone());
        }
    }
    let node = state
        .streaming
        .workers
        .entry(key)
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
    let was_running = node.status == WorkerStatus::Running;
    let was_finished = node.status.terminal() || node.finished_at.is_some();
    node.status = WorkerStatus::from_state(state_name, stop_reason);
    node.stop_reason = stop_reason.map(str::to_owned);
    node.waits_for = update.get("state").and_then(waits_for);
    if was_finished && !node.status.terminal() {
        node.error.clear();
        node.warning.clear();
        node.elapsed_ms = None;
        node.finished_at = None;
    }
    if let Some(elapsed_ms) = update.get("elapsed_ms").and_then(Value::as_u64) {
        node.elapsed_ms = Some(elapsed_ms);
    }
    if node.status.terminal() && node.status != WorkerStatus::Done {
        node.stop_running_tools();
    }
    if live {
        if node.status == WorkerStatus::Running && (node.started_at.is_none() || was_finished) {
            node.started_at = Some(Instant::now());
            node.finished_at = None;
        }
        if node.status == WorkerStatus::Running && !was_running {
            node.last_progress_at = Some(Instant::now());
        }
        if node.status.terminal() && node.finished_at.is_none() {
            node.finished_at = Some(Instant::now());
        }
    }
    if is_new && !state.is_research_agent(child_id) {
        state.push_row(TranscriptItem::WorkerAnchor(child_id.to_owned()));
    }
    state.bump_transcript();
}

pub(crate) fn apply_worker_notice(state: &mut TuiState, session_id: &str, update: &Value) {
    let Some(text) = notice_text(update) else {
        return;
    };
    let Some(node) = state.worker_mut(session_id) else {
        return;
    };
    let text = without_control_characters(&text);
    let worker_goes_on = update
        .get("severity")
        .and_then(Value::as_str)
        .is_some_and(|severity| {
            ["warning", "info"]
                .iter()
                .any(|known| severity.eq_ignore_ascii_case(known))
        });
    if worker_goes_on {
        node.warning = text;
    } else {
        node.error = text;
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
    let shown = without_control_characters(&text);
    let failed = terminal_stop_reason == Some("error");
    let completed = matches!(terminal_stop_reason, None | Some("completed"));
    node.push_message(dispatched, shown.clone());
    if dispatched {
        node.task.clone_from(&shown);
        node.report.clear();
        node.error.clear();
        node.warning.clear();
        node.summary = first_nonempty_line(&text);
    } else {
        node.report.clone_from(&shown);
        if failed && node.error.is_empty() {
            node.error = update
                .get("failureReason")
                .and_then(Value::as_str)
                .map_or_else(
                    || report_without_worker_name(&shown, &node.name),
                    without_control_characters,
                );
        }
        if completed {
            node.summary = first_nonempty_line(&text);
        }
    }
    let name = node.name.clone();
    if !dispatched {
        let report = WorkerReport {
            worker: worker_id.to_owned(),
            name,
            text: shown,
            end: terminal_stop_reason.map(|reason| WorkerStatus::from_state("idle", Some(reason))),
        };
        show_worker_message(state, recipient, report);
    }
    state.bump_transcript();
}

fn show_worker_message(state: &mut TuiState, recipient: &str, report: WorkerReport) {
    let open_session = state.session.logical_session_id.map(|id| id.to_string());
    if open_session.as_deref() != Some(recipient)
        || report.text.trim().is_empty()
        || state.is_research_agent(&report.worker)
    {
        return;
    }
    state.commit_streaming_thought();
    if state
        .streaming
        .streaming_message_id
        .as_ref()
        .is_some_and(|id| !id.is_empty())
    {
        state.set_answer_aside();
    }
    state.push_row(TranscriptItem::WorkerMessage(Box::new(report)));
}

pub(crate) fn apply_worker_stream_update(state: &mut TuiState, session_id: &str, update: &Value) {
    let Some(node) = state.worker_mut(session_id) else {
        return;
    };
    let kind = update
        .get("sessionUpdate")
        .and_then(Value::as_str)
        .unwrap_or("");
    apply_worker_metadata(node, update);
    if !matches!(kind, "state_update" | "notice" | "session_notice") {
        node.last_progress_at = Some(Instant::now());
    }
    match kind {
        "agent_thought_chunk" | "agent_thought" => {
            if let Some(text) = update.get("content").and_then(message_text) {
                let id = update
                    .get("messageId")
                    .and_then(Value::as_str)
                    .unwrap_or("");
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
                .unwrap_or("");
            if matches!(update.get("content"), Some(Value::Null)) {
                node.remove_text_activity(WorkerTextKind::Output, id);
            } else if let Some(text) = update.get("content").and_then(message_text) {
                node.push_text_activity(WorkerTextKind::Output, id, &text, kind == "agent_message");
            }
        }
        "tool_call" | "tool_call_update" => apply_tool_call(state, session_id, update),
        "tool_call_content_chunk" | "terminal_update" | "terminal_output_chunk" => {
            apply_tool_output(state, session_id, update);
        }
        "plan_update" => {
            let plan = plan_text(&plan_steps(update));
            if !plan.is_empty() {
                node.push_text_activity(WorkerTextKind::Plan, "plan", &plan, true);
            }
        }
        _ => {}
    }
    state.bump_transcript();
}

pub(crate) fn apply_worker_metadata(node: &mut WorkerNode, update: &Value) {
    if let Some(tier) = update.get("tier").and_then(Value::as_str) {
        tier.clone_into(&mut node.tier);
    }
    if let Some(name) = update
        .get("worker_name")
        .or_else(|| update.get("title"))
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
    {
        name.clone_into(&mut node.name);
        name.clone_into(&mut node.title);
    }
    if let Some(cwd) = update.get("cwd").and_then(Value::as_str) {
        cwd.clone_into(&mut node.cwd);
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
    let Some(node) = state.worker_mut(session_id) else {
        return;
    };
    apply_worker_metadata(node, update);
    if let Some(model) = update
        .get("currentModelId")
        .or_else(|| update.get("modelId"))
        .or_else(|| {
            let models = update.get("models")?;
            models.get("currentModelId")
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
    let Some(node) = state.worker_mut(session_id) else {
        return;
    };
    apply_worker_metadata(node, update);
    node.usage = Usage::read(update);
}
