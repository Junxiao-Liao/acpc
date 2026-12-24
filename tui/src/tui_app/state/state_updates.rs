use serde_json::Value;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::state::{TranscriptItem, TuiState};
use crate::tui_app::worker_updates::{
    apply_worker_controls, apply_worker_notice, apply_worker_session_message,
    apply_worker_snapshot, apply_worker_stream_update, apply_worker_usage,
};

use crate::tui_app::worker_display::active_actor_label;

pub(crate) fn terminal_lookup_key(scope: &str, terminal_id: &str) -> String {
    format!("{scope}\u{1f}{terminal_id}")
}

pub(crate) fn link_terminal_calls(
    state: &mut TuiState,
    scope: &str,
    call_id: &str,
    terminals: &[String],
) {
    for terminal_id in terminals {
        let key = terminal_lookup_key(scope, terminal_id);
        state
            .streaming
            .terminal_tool_calls
            .insert(key.clone(), call_id.to_owned());
        if let Some((command, output, exit_code, exited)) = terminal_snapshot(state, &key) {
            apply_terminal_snapshot_to_tool(state, call_id, command, output, exit_code, exited);
        }
    }
}

pub(crate) fn apply_terminal_event(state: &mut TuiState, scope: &str, update: &Value) -> bool {
    let Some(patch) = crate::tui_app::tool_detail::patch_from_terminal_event(update) else {
        return false;
    };
    let key = terminal_lookup_key(scope, &patch.terminal_id);
    {
        let entry = state
            .streaming
            .terminal_streams
            .entry(key.clone())
            .or_default();
        if patch.command.is_some() {
            entry.command = patch.command;
        }
        if let Some(bytes) = patch.output_replace {
            entry.output = bounded_bytes(bytes);
            entry.has_output = true;
        }
        if let Some(bytes) = patch.output_append {
            append_bounded_bytes(&mut entry.output, &bytes);
            entry.has_output = true;
        }
        if patch.exit_code.is_some() {
            entry.exit_code = patch.exit_code;
        }
        if let Some(exited) = patch.exited {
            entry.exited = exited;
            if !exited {
                entry.exit_code = None;
            }
        }
    }
    let Some((command, output, exit_code, exited)) = terminal_snapshot(state, &key) else {
        return true;
    };
    let fallback_call_id = if scope.is_empty() {
        patch.terminal_id.clone()
    } else {
        terminal_lookup_key(scope, &patch.terminal_id)
    };
    let call_id = state
        .streaming
        .terminal_tool_calls
        .get(&key)
        .cloned()
        .unwrap_or(fallback_call_id);
    if apply_terminal_snapshot_to_tool(state, &call_id, command, output, exit_code, exited) {
        state.bump_transcript();
    }
    true
}

fn terminal_snapshot(
    state: &TuiState,
    key: &str,
) -> Option<(Option<String>, Option<String>, Option<i32>, bool)> {
    state.streaming.terminal_streams.get(key).map(|stream| {
        (
            stream.command.clone(),
            stream
                .has_output
                .then(|| String::from_utf8_lossy(&stream.output).into_owned()),
            stream.exit_code,
            stream.exited,
        )
    })
}

fn apply_terminal_snapshot_to_tool(
    state: &mut TuiState,
    call_id: &str,
    command: Option<String>,
    output: Option<String>,
    exit_code: Option<i32>,
    exited: bool,
) -> bool {
    let binding_start = state
        .streaming
        .binding_start_index
        .min(state.streaming.transcript.len());
    let Some(existing) = state.streaming.transcript[binding_start..]
        .iter_mut()
        .rev()
        .find(|item| matches!(item, TranscriptItem::Tool { call_id: id, .. } if id == call_id))
    else {
        return false;
    };
    let status = if exited
        && matches!(
            &*existing,
            TranscriptItem::Tool { status, .. }
                if crate::tui_app::tool_detail::tool_status_is_active(status)
        ) {
        match exit_code {
            Some(0) => Some("completed"),
            Some(_) => Some("failed"),
            None => Some("completed"),
        }
    } else {
        None
    };
    crate::tui_app::tool_detail::apply_patch(
        existing,
        crate::tui_app::tool_detail::ToolDetailPatch {
            command,
            output_replace: output,
            exit_code,
            ..crate::tui_app::tool_detail::ToolDetailPatch::default()
        },
        None,
        status,
    );
    true
}

fn append_bounded_bytes(output: &mut Vec<u8>, addition: &[u8]) {
    if output.len() >= crate::tui_app::tool_detail::TOOL_OUTPUT_CAP {
        return;
    }
    let remaining = crate::tui_app::tool_detail::TOOL_OUTPUT_CAP - output.len();
    output.extend_from_slice(&addition[..addition.len().min(remaining)]);
}

fn bounded_bytes(bytes: Vec<u8>) -> Vec<u8> {
    let mut output = Vec::new();
    append_bounded_bytes(&mut output, &bytes);
    output
}

pub(crate) fn apply_agent_update(state: &mut TuiState, update: &Value) {
    let kind = update
        .get("sessionUpdate")
        .and_then(Value::as_str)
        .unwrap_or("");
    match kind {
        "agent_thought_chunk" | "agent_thought" => {
            if let Some(text) = update.get("content").and_then(message_text) {
                if state.streaming.streaming_actor.is_none() {
                    state.streaming.streaming_actor = active_actor_label(state);
                }
                if kind == "agent_thought_chunk" {
                    state.streaming.streaming_thought.push_str(&text);
                } else {
                    state.streaming.streaming_thought = text;
                }
                state.bump_transcript();
            }
        }
        "agent_message_chunk" | "agent_message" => {
            if state.commit_streaming_thought() {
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
            let fallback_title = t!(app::TOOL_FALLBACK).into_owned();
            let title = crate::tui_app::tool_detail::patch_text_field(
                update,
                &["title", "name"],
                &fallback_title,
            );
            let status =
                crate::tui_app::tool_detail::patch_text_field(update, &["status"], "pending");
            state.flush_streaming();
            let removed = status.as_deref() == Some("deleted")
                || update.get("deleted").and_then(Value::as_bool) == Some(true);
            if removed && !call_id.is_empty() {
                state.streaming.transcript.retain(|item| {
                    !matches!(item, TranscriptItem::Tool { call_id: id, .. } if id == &call_id)
                });
                state.streaming.expanded_tool_cards.remove(&call_id);
                if state.streaming.focused_tool_card.as_deref() == Some(call_id.as_str()) {
                    state.streaming.focused_tool_card = None;
                }
                state.bump_transcript();
                return;
            }
            let patch = crate::tui_app::tool_detail::patch_from_update(update);
            let terminals = patch.terminals.clone();
            let binding_start = state
                .streaming
                .binding_start_index
                .min(state.streaming.transcript.len());
            if !call_id.is_empty()
                && let Some(existing) = state.streaming.transcript[binding_start..].iter_mut().rev().find(
                    |item| matches!(item, TranscriptItem::Tool { call_id: id, .. } if id == &call_id),
                )
            {
                crate::tui_app::tool_detail::apply_patch(
                    existing,
                    patch,
                    title.as_deref(),
                    status.as_deref(),
                );
                link_terminal_calls(state, "", &call_id, &terminals);
                state.bump_transcript();
                return;
            }
            let mut output = String::new();
            if let Some(text) = patch.output_replace.as_deref() {
                crate::tui_app::tool_detail::replace_bounded(&mut output, text);
            }
            state.streaming.transcript.push(TranscriptItem::Tool {
                call_id: call_id.clone(),
                title: title.unwrap_or_else(|| t!(app::TOOL_FALLBACK).into_owned()),
                status: status.unwrap_or_else(|| "pending".to_owned()),
                actor: active_actor_label(state),
                kind: patch.kind,
                input: patch.input,
                output,
                exit_code: patch.exit_code,
                command: patch.command,
                target: patch.target,
                locations: patch.locations,
                diffs: patch.diffs,
            });
            link_terminal_calls(state, "", &call_id, &terminals);
            state.bump_transcript();
        }
        "terminal_update" | "terminal_output_chunk" => {
            apply_terminal_event(state, "", update);
        }
        "tool_call_content_chunk" => {
            let Some(call_id) = crate::tui_app::tool_detail::chunk_call_id(update) else {
                return;
            };
            let patch = crate::tui_app::tool_detail::patch_from_chunk(update);
            let terminals = patch.terminals.clone();
            let binding_start = state
                .streaming
                .binding_start_index
                .min(state.streaming.transcript.len());
            if let Some(existing) = state.streaming.transcript[binding_start..].iter_mut().rev().find(
                |item| matches!(item, TranscriptItem::Tool { call_id: id, .. } if id == &call_id),
            ) {
                crate::tui_app::tool_detail::apply_patch(existing, patch, None, None);
                link_terminal_calls(state, "", &call_id, &terminals);
                state.bump_transcript();
            }
        }
        "usage_update" => state.update_usage_summary(update),
        "current_mode_update" => {
            if let Some(mode) = current_mode_id(update) {
                state.session.approval_mode = mode.to_owned();
            }
            state.session.controls.apply_session_update(update);
        }
        "session_notice" => {
            if let Some(msg) = update.get("message").and_then(Value::as_str) {
                state.push_system(msg);
            }
        }
        _ => {}
    }
}

pub(crate) fn apply_orchestration_update(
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
        "notice" if !is_lead_scoped(state, session_id) => {
            apply_worker_notice(state, session_id, update);
        }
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
                state.session.controls.apply_session_update(update);
                if kind == "current_mode_update"
                    && let Some(mode) = current_mode_id(update)
                {
                    state.session.approval_mode = mode.to_owned();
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
        | "tool_call_content_chunk"
        | "terminal_update"
        | "terminal_output_chunk"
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
        .session
        .logical_session_id
        .is_some_and(|id| id.to_string() == session_id)
}

fn append_message_chunk(state: &mut TuiState, message_id: &str, text: &str) {
    if text.is_empty() {
        return;
    }
    if state.streaming.streaming_message_id.as_deref() == Some(message_id) {
        state.streaming.streaming_assistant.push_str(text);
        state.bump_transcript();
        return;
    }
    if !state.streaming.streaming_assistant.is_empty() {
        state.flush_streaming();
    }
    if !message_id.is_empty()
        && let Some(index) = state.streaming.message_positions.get(message_id).copied()
        && let Some(TranscriptItem::Assistant { text: existing, .. }) =
            state.streaming.transcript.get_mut(index)
    {
        existing.push_str(text);
        state.bump_transcript();
        return;
    }
    state.streaming.streaming_message_id = Some(message_id.to_owned());
    state.streaming.streaming_actor = active_actor_label(state);
    state.streaming.streaming_assistant.push_str(text);
    state.bump_transcript();
}

fn apply_full_message(state: &mut TuiState, message_id: &str, content: Option<&Value>) {
    if matches!(content, Some(Value::Null)) {
        if state.streaming.streaming_message_id.as_deref() == Some(message_id) {
            state.streaming.streaming_message_id = None;
            state.streaming.streaming_assistant.clear();
            state.streaming.streaming_actor = None;
        }
        if !message_id.is_empty()
            && let Some(index) = state.streaming.message_positions.get(message_id).copied()
        {
            state.remove_transcript_item(index);
        }
        state.bump_transcript();
        return;
    }
    let Some(text) = content.and_then(message_text) else {
        return;
    };
    if state.streaming.streaming_message_id.as_deref() == Some(message_id) {
        state.streaming.streaming_assistant = text;
        state.bump_transcript();
        return;
    }
    if !message_id.is_empty()
        && let Some(index) = state.streaming.message_positions.get(message_id).copied()
        && let Some(TranscriptItem::Assistant { text: existing, .. }) =
            state.streaming.transcript.get_mut(index)
    {
        *existing = text;
        state.bump_transcript();
        return;
    }
    if !state.streaming.streaming_assistant.is_empty() {
        state.flush_streaming();
    }
    let index = state.streaming.transcript.len();
    state.streaming.transcript.push(TranscriptItem::Assistant {
        text,
        actor: active_actor_label(state),
    });
    if !message_id.is_empty() {
        state
            .streaming
            .message_positions
            .insert(message_id.to_owned(), index);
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
