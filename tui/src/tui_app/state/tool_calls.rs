use serde_json::Value;

use rust_i18n::t;

use super::terminal_output::{apply_terminal_event, link_terminal_calls};
use crate::strings::app;
use crate::tui_app::render::tools::images::ImageFiles;
use crate::tui_app::state::{FocusedTranscriptItem, ToolCall, TranscriptItem, TuiState};
use crate::tui_app::tool_detail::{
    apply_patch, chunk_call_id, patch_from_chunk, patch_from_update, patch_text_field,
    tool_status_is_active,
};
use crate::tui_app::worker_display::active_actor_label;
use crate::tui_app::worker_tree::WorkerActivity;

impl ToolCall {
    pub(crate) fn from_update(update: &Value) -> Self {
        let mut call = Self::new("", None);
        call.follow(update, &ImageFiles::default());
        call
    }

    fn new(call_id: &str, actor: Option<String>) -> Self {
        Self {
            call_id: call_id.to_owned(),
            title: t!(app::TOOL_FALLBACK).into_owned(),
            status: "pending".to_owned(),
            actor,
            ..Self::default()
        }
    }

    fn follow(&mut self, update: &Value, files: &ImageFiles) -> Vec<String> {
        let title = patch_text_field(update, &["title", "name"], &t!(app::TOOL_FALLBACK));
        let status = patch_text_field(update, &["status"], "pending");
        let mut patch = patch_from_update(update);
        let terminals = std::mem::take(&mut patch.terminals);
        apply_patch(self, patch, title.as_deref(), status.as_deref(), files);
        terminals
    }

    pub(crate) fn stop_if_running(&mut self) {
        if tool_status_is_active(&self.status) {
            "cancelled".clone_into(&mut self.status);
        }
    }
}

pub(crate) fn scoped_call_id(worker: &str, call_id: &str) -> String {
    if worker.is_empty() || call_id.is_empty() {
        call_id.to_owned()
    } else {
        format!("{worker}\u{1f}{call_id}")
    }
}

pub(super) fn tool_call_mut<'a>(
    state: &'a mut TuiState,
    worker: &str,
    call_id: &str,
) -> Option<&'a mut ToolCall> {
    if call_id.is_empty() {
        return None;
    }
    if !worker.is_empty() {
        return state.worker_mut(worker)?.tool_call_mut(call_id);
    }
    state
        .streaming
        .transcript
        .iter_mut()
        .skip(state.streaming.binding_start_index)
        .rev()
        .find_map(|item| match item {
            TranscriptItem::Tool(call) if call.call_id == call_id => Some(&mut **call),
            _ => None,
        })
}

pub(crate) fn apply_tool_call(state: &mut TuiState, worker: &str, update: &Value) {
    let call_id = update
        .get("toolCallId")
        .or_else(|| update.get("id"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let call_id = scoped_call_id(worker, call_id);
    let removed = update.get("status").and_then(Value::as_str) == Some("deleted")
        || update.get("deleted").and_then(Value::as_bool) == Some(true);
    if removed && !call_id.is_empty() {
        remove_tool_call(state, worker, &call_id);
        return;
    }
    let files = state.streaming.image_files.clone();
    let terminals = if let Some(known) = tool_call_mut(state, worker, &call_id) {
        known.follow(update, &files)
    } else {
        let mut call = ToolCall::new(&call_id, active_actor_label(state));
        let terminals = call.follow(update, &files);
        add_tool_call(state, worker, call);
        terminals
    };
    link_terminal_calls(state, worker, &call_id, &terminals);
    state.bump_transcript();
}

fn add_tool_call(state: &mut TuiState, worker: &str, call: ToolCall) {
    let call = Box::new(call);
    if worker.is_empty() {
        state.push_row(TranscriptItem::Tool(call));
    } else if let Some(node) = state.worker_mut(worker) {
        node.push_activity(WorkerActivity::Tool(call));
    }
}

pub(crate) fn apply_tool_output(state: &mut TuiState, worker: &str, update: &Value) {
    if apply_terminal_event(state, worker, update) {
        return;
    }
    let Some(call_id) = chunk_call_id(update).map(|id| scoped_call_id(worker, &id)) else {
        return;
    };
    let mut patch = patch_from_chunk(update);
    let terminals = std::mem::take(&mut patch.terminals);
    let files = state.streaming.image_files.clone();
    if let Some(known) = tool_call_mut(state, worker, &call_id) {
        apply_patch(known, patch, None, None, &files);
        link_terminal_calls(state, worker, &call_id, &terminals);
        state.bump_transcript();
    }
}

fn remove_tool_call(state: &mut TuiState, worker: &str, call_id: &str) {
    let is_removed_call = |item: &TranscriptItem| matches!(item, TranscriptItem::Tool(call) if call.call_id == call_id);
    if let Some(node) = state.worker_mut(worker) {
        node.remove_tool(call_id);
    }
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

pub(crate) fn stop_running_tools(state: &mut TuiState) {
    for row in &mut state.streaming.transcript {
        if let TranscriptItem::Tool(call) = row {
            call.stop_if_running();
        }
    }
    for node in state.streaming.workers.values_mut() {
        node.stop_running_tools();
    }
    state.bump_transcript();
}
