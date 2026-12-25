use serde_json::Value;

use rust_i18n::t;

use super::terminal_output::link_terminal_calls;
use crate::strings::app;
use crate::tui_app::state::{FocusedTranscriptItem, TranscriptItem, TuiState};
use crate::tui_app::tool_detail::{
    ToolDetailPatch, apply_patch, chunk_call_id, patch_from_chunk, patch_from_update,
    patch_text_field, replace_bounded, tool_status_is_active,
};
use crate::tui_app::worker_display::active_actor_label;
use crate::tui_app::worker_transcript_rows::scoped_stream_key;

pub(super) fn find_tool_call_in_current_binding<'a>(
    state: &'a mut TuiState,
    call_id: &str,
) -> Option<&'a mut TranscriptItem> {
    state
        .streaming
        .transcript
        .iter_mut()
        .skip(state.streaming.binding_start_index)
        .rev()
        .find(|item| matches!(item, TranscriptItem::Tool { call_id: id, .. } if id == call_id))
}

pub(super) fn apply_tool_call(state: &mut TuiState, update: &Value) {
    let call_id = update
        .get("toolCallId")
        .or_else(|| update.get("id"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let fallback_title = t!(app::TOOL_FALLBACK).into_owned();
    let title = patch_text_field(update, &["title", "name"], &fallback_title);
    let status = patch_text_field(update, &["status"], "pending");
    state.flush_streaming();
    let deleted = status.as_deref() == Some("deleted")
        || update.get("deleted").and_then(Value::as_bool) == Some(true);
    if deleted && !call_id.is_empty() {
        remove_tool_call(state, call_id);
        return;
    }
    let patch = patch_from_update(update);
    let terminals = patch.terminals.clone();
    if !call_id.is_empty()
        && let Some(existing) = find_tool_call_in_current_binding(state, call_id)
    {
        apply_patch(existing, patch, title.as_deref(), status.as_deref());
    } else {
        push_tool_call(
            state,
            call_id,
            title.unwrap_or(fallback_title),
            status.unwrap_or_else(|| "pending".to_owned()),
            patch,
        );
    }
    link_terminal_calls(state, "", call_id, &terminals);
    state.bump_transcript();
}

pub(super) fn apply_tool_call_content_chunk(state: &mut TuiState, update: &Value) {
    let Some(call_id) = chunk_call_id(update) else {
        return;
    };
    let patch = patch_from_chunk(update);
    let terminals = patch.terminals.clone();
    if let Some(existing) = find_tool_call_in_current_binding(state, &call_id) {
        apply_patch(existing, patch, None, None);
        link_terminal_calls(state, "", &call_id, &terminals);
        state.bump_transcript();
    }
}

pub(crate) fn remove_tool_call(state: &mut TuiState, call_id: &str) {
    let is_removed_call = |item: &TranscriptItem| matches!(item, TranscriptItem::Tool { call_id: id, .. } if id == call_id);
    while let Some(index) = state.streaming.transcript.iter().rposition(is_removed_call) {
        state.remove_transcript_item(index);
    }
    state.streaming.expanded_tool_cards.remove(call_id);
    state
        .streaming
        .focused_transcript_item
        .take_if(|focused| matches!(focused, FocusedTranscriptItem::ToolCard(id) if id == call_id));
    state.bump_transcript();
}

fn push_tool_call(
    state: &mut TuiState,
    call_id: &str,
    title: String,
    status: String,
    patch: ToolDetailPatch,
) {
    let mut output = String::new();
    if let Some(text) = patch.output_replace.as_deref() {
        replace_bounded(&mut output, text);
    }
    let actor = active_actor_label(state);
    state.push_row(TranscriptItem::Tool {
        call_id: call_id.to_owned(),
        title,
        status,
        actor,
        kind: patch.kind,
        input: patch.input,
        output,
        exit_code: patch.exit_code,
        command: patch.command,
        target: patch.target,
        locations: patch.locations,
        diffs: patch.diffs,
    });
}

pub(crate) fn stop_running_tools(state: &mut TuiState, worker: Option<&str>) {
    let calls_there = worker.map_or_default(|session_id| scoped_stream_key(session_id, ""));
    for row in &mut state.streaming.transcript {
        if let TranscriptItem::Tool {
            call_id, status, ..
        } = row
            && call_id.starts_with(&calls_there)
            && tool_status_is_active(status)
        {
            "cancelled".clone_into(status);
        }
    }
    state.bump_transcript();
}
