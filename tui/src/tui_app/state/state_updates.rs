use acpc_protocol::orchestration::{BOARD_UPDATE, RESEARCH_UPDATE};
use serde_json::Value;

use super::plan::apply_plan;
pub(crate) use super::tool_calls::{apply_tool_call, apply_tool_output, stop_running_tools};
use crate::notice_text::notice_text;
use crate::tui_app::board_state::apply_board_update;
use crate::tui_app::research_runs::apply_research_update;
use crate::tui_app::state::TuiState;
use crate::tui_app::worker_display::active_actor_label;
use crate::tui_app::worker_updates::{
    apply_worker_controls, apply_worker_notice, apply_worker_session_message,
    apply_worker_snapshot, apply_worker_stream_update, apply_worker_usage,
};

pub(crate) fn apply_agent_update(state: &mut TuiState, update: &Value) {
    let kind = update_kind(update);
    match kind {
        "agent_thought_chunk" | "agent_thought" => apply_thought(state, kind, update),
        "agent_message_chunk" | "agent_message" => apply_message(state, kind, update),
        "tool_call" | "tool_call_update" => {
            state.flush_streaming();
            apply_tool_call(state, "", update);
        }
        "terminal_update" | "terminal_output_chunk" | "tool_call_content_chunk" => {
            apply_tool_output(state, "", update);
        }
        "plan_update" => apply_plan(state, update),
        "state_update" => state.flush_streaming(),
        "usage_update" => state.update_usage(update),
        "current_mode_update" => {
            if let Some(mode) = current_mode_id(update) {
                state.session.enter_mode(mode.to_owned());
            }
            state.session.controls.apply_session_update(update);
        }
        "session_notice" => {
            if let Some(msg) = update.get("message").and_then(Value::as_str) {
                state.flush_streaming();
                state.push_system(msg);
            }
        }
        "notice" => {
            if let Some(text) = notice_text(update)
                && !state.last_row_says(&text)
            {
                state.flush_streaming();
                state.push_system(text);
            }
        }
        _ => {}
    }
}

fn update_kind(update: &Value) -> &str {
    update
        .get("sessionUpdate")
        .and_then(Value::as_str)
        .unwrap_or("")
}

fn apply_thought(state: &mut TuiState, kind: &str, update: &Value) {
    let Some(text) = update.get("content").and_then(message_text) else {
        return;
    };
    if kind == "agent_thought_chunk"
        && !state.streaming.streaming_thought.is_empty()
        && state.streaming.streaming_assistant.is_empty()
    {
        state.streaming.streaming_thought.push_str(&text);
        state.bump_streamed_text();
        return;
    }
    state.set_answer_aside();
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

fn apply_message(state: &mut TuiState, kind: &str, update: &Value) {
    state.commit_streaming_thought();
    let message_id = update
        .get("messageId")
        .and_then(Value::as_str)
        .unwrap_or("");
    let content = update.get("content");
    if kind != "agent_message_chunk" {
        apply_full_message(state, message_id, content);
    } else if let Some(text) = content.and_then(message_text) {
        append_message_chunk(state, message_id, &text);
    }
}

pub(crate) fn apply_orchestration_update(
    state: &mut TuiState,
    session_id: &str,
    update: &Value,
    live: bool,
) {
    let kind = update_kind(update);
    match kind {
        RESEARCH_UPDATE => apply_research_update(state, update),
        BOARD_UPDATE => apply_board_update(state, update, live),
        "subagent_update" => apply_worker_snapshot(state, session_id, update, live),
        "session_message" => apply_worker_session_message(state, session_id, update),
        "notice" if !is_lead_scoped(state, session_id) => {
            apply_worker_notice(state, session_id, update);
        }
        "usage_update" => {
            if is_lead_scoped(state, session_id) {
                state.update_usage(update);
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
                    state.session.enter_mode(mode.to_owned());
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
        | "state_update"
        | "notice"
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
        state.bump_streamed_text();
        return;
    }
    state.set_answer_aside();
    if let Some(existing) = state.pushed_message_mut(message_id) {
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
        state.remove_pushed_message(message_id);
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
    if let Some(existing) = state.pushed_message_mut(message_id) {
        *existing = text;
        state.bump_transcript();
        return;
    }
    let actor = active_actor_label(state);
    state.push_message(message_id.to_owned(), text, actor);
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
