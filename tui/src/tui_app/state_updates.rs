use serde_json::Value;

use crate::tui_app::state::{TranscriptItem, TuiState};
use crate::tui_app::worker_updates::{
    apply_worker_controls, apply_worker_session_message, apply_worker_snapshot,
    apply_worker_stream_update, apply_worker_usage,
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
            let patch = crate::tui_app::tool_detail::patch_from_update(update);
            let binding_start = state.binding_start_index.min(state.transcript.len());
            if !call_id.is_empty() && let Some(TranscriptItem::Tool {
                title: existing_title,
                status: existing_status,
                kind: existing_kind,
                input: existing_input,
                output: existing_output,
                exit_code: existing_exit,
                ..
            }) = state.transcript[binding_start..].iter_mut().rev().find(
                |item| matches!(item, TranscriptItem::Tool { call_id: id, .. } if id == &call_id),
            ) {
                if title != "tool" {
                    *existing_title = title;
                }
                *existing_status = status;
                if patch.kind.is_some() {
                    *existing_kind = patch.kind;
                }
                if patch.input.is_some() {
                    *existing_input = patch.input;
                }
                if let Some(text) = patch.output_replace {
                    crate::tui_app::tool_detail::replace_bounded(existing_output, &text);
                }
                if let Some(text) = patch.output_append {
                    crate::tui_app::tool_detail::append_bounded(existing_output, &text);
                }
                if patch.exit_code.is_some() {
                    *existing_exit = patch.exit_code;
                }
                state.bump_transcript();
                return;
            }
            let mut output = String::new();
            if let Some(text) = patch.output_replace {
                crate::tui_app::tool_detail::replace_bounded(&mut output, &text);
            }
            state.transcript.push(TranscriptItem::Tool {
                call_id,
                title,
                status,
                actor: active_actor_label(state),
                kind: patch.kind,
                input: patch.input,
                output,
                exit_code: patch.exit_code,
            });
            state.bump_transcript();
        }
        "tool_call_content_chunk" | "terminal_update" | "terminal_output_chunk" => {
            let Some(call_id) = crate::tui_app::tool_detail::chunk_call_id(update) else {
                return;
            };
            let patch = crate::tui_app::tool_detail::patch_from_chunk(update);
            let binding_start = state.binding_start_index.min(state.transcript.len());
            if let Some(TranscriptItem::Tool {
                output: existing_output,
                ..
            }) = state.transcript[binding_start..].iter_mut().rev().find(
                |item| matches!(item, TranscriptItem::Tool { call_id: id, .. } if id == &call_id),
            ) {
                if let Some(text) = patch.output_append {
                    crate::tui_app::tool_detail::append_bounded(existing_output, &text);
                }
                if let Some(text) = patch.output_replace {
                    crate::tui_app::tool_detail::replace_bounded(existing_output, &text);
                }
                state.bump_transcript();
            }
        }
        "usage_update" => state.update_usage_summary(update),
        "current_mode_update" => {
            if let Some(mode) = current_mode_id(update) {
                state.approval_mode = mode.to_owned();
            }
            state.controls.apply_session_update(update);
        }
        "session_notice" => {
            if let Some(msg) = update.get("message").and_then(Value::as_str) {
                state.push_system(msg);
            }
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
                state.update_usage_summary(update);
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
                if kind == "current_mode_update"
                    && let Some(mode) = current_mode_id(update)
                {
                    state.approval_mode = mode.to_owned();
                }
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
        | "plan_update"
        | "session_notice" => {
            if is_lead_scoped(state, session_id) {
                apply_agent_update(state, update);
            } else {
                apply_worker_stream_update(state, session_id, update);
            }
        }
        _ => {}
    }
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

fn current_mode_id(update: &Value) -> Option<&str> {
    update
        .get("currentModeId")
        .or_else(|| update.get("modeId"))
        .or_else(|| update.get("current_mode_id"))
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
}

pub(crate) fn message_text(content: &Value) -> Option<String> {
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
