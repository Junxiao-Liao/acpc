use crate::strings::app;
use crate::tui_app::state::{TranscriptItem, TuiState};
use crate::tui_app::state_updates::{
    apply_terminal_event, link_terminal_calls, message_text, remove_tool_call,
};
use crate::tui_app::tool_detail::{
    ToolDetailPatch, apply_patch, chunk_call_id, patch_from_chunk, patch_from_update,
    patch_text_field, replace_bounded,
};

use acpc_core::orchestration::OMISSION_MARKER;
use rust_i18n::t;
use serde_json::Value;

pub(crate) fn scoped_stream_key(session_id: &str, item_id: &str) -> String {
    format!("{session_id}\u{1f}{item_id}")
}

pub(super) fn dispatch_prefix(actor: &str) -> String {
    format!("→ {actor} · ")
}

pub(super) fn already_reported_since_dispatch(state: &TuiState, actor: &str, report: &str) -> bool {
    let dispatch = dispatch_prefix(actor);
    state
        .streaming
        .transcript
        .iter()
        .rev()
        .take_while(
            |item| !matches!(item, TranscriptItem::System(text) if text.starts_with(&dispatch)),
        )
        .find_map(|item| match item {
            TranscriptItem::Assistant {
                text,
                actor: Some(row_actor),
            } if row_actor == actor => Some(text),
            _ => None,
        })
        .is_some_and(|last_message| have_the_same_end(report, last_message))
}

fn have_the_same_end(report: &str, message: &str) -> bool {
    let report = report
        .strip_prefix(OMISSION_MARKER)
        .unwrap_or(report)
        .trim();
    let message = message.trim();
    !message.is_empty() && (report.ends_with(message) || message.ends_with(report))
}

pub(crate) fn worker_row_actor(state: &TuiState, session_id: &str) -> String {
    state
        .worker_key_for_session(session_id)
        .and_then(|key| {
            state
                .streaming
                .workers
                .get(&key)
                .map(|node| node.name.clone())
        })
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| session_id.to_owned())
}

pub(crate) fn flush_worker_streaming(state: &mut TuiState, session_id: &str) {
    let Some(buffer) = state.streaming.worker_streaming.remove(session_id) else {
        return;
    };
    let actor = if buffer.actor.is_empty() {
        worker_row_actor(state, session_id)
    } else {
        buffer.actor.clone()
    };
    let actor = if actor.is_empty() { None } else { Some(actor) };
    if !buffer.thought.is_empty() {
        let expanded = state
            .streaming
            .expanded_streaming_thoughts
            .remove(session_id);
        let index = state.streaming.transcript.len();
        state.streaming.transcript.push(TranscriptItem::Thought {
            text: buffer.thought,
            actor: actor.clone(),
        });
        if expanded {
            state.streaming.expanded_transcript_folds.insert(index);
        }
    }
    if !buffer.assistant.is_empty() {
        let index = state.streaming.transcript.len();
        state.streaming.transcript.push(TranscriptItem::Assistant {
            text: buffer.assistant,
            actor,
        });
        if let Some(id) = buffer.message_id
            && !id.is_empty()
        {
            state
                .streaming
                .message_positions
                .insert(scoped_stream_key(session_id, &id), index);
        }
    }
    state.bump_transcript();
}

fn worker_buffer<'a>(
    state: &'a mut TuiState,
    session_id: &str,
) -> &'a mut crate::tui_app::state::WorkerStreaming {
    let actor = worker_row_actor(state, session_id);
    let entry = state
        .streaming
        .worker_streaming
        .entry(session_id.to_owned())
        .or_default();
    if entry.actor.is_empty() || entry.actor == session_id {
        entry.actor = actor;
    }
    entry
}

pub(crate) fn mirror_worker_stream_row(
    state: &mut TuiState,
    session_id: &str,
    kind: &str,
    update: &Value,
) {
    if state.is_research_agent(session_id) {
        return;
    }
    match kind {
        "agent_thought_chunk" => mirror_thought(state, session_id, update, TextWrite::Append),
        "agent_thought" => mirror_thought(state, session_id, update, TextWrite::Replace),
        "agent_message_chunk" => mirror_message(state, session_id, update, TextWrite::Append),
        "agent_message" => mirror_message(state, session_id, update, TextWrite::Replace),
        "tool_call" | "tool_call_update" => mirror_tool_call(state, session_id, update),
        "terminal_update" | "terminal_output_chunk" => {
            if !apply_terminal_event(state, session_id, update) {
                mirror_tool_content_chunk(state, session_id, update);
            }
        }
        "tool_call_content_chunk" => mirror_tool_content_chunk(state, session_id, update),
        _ => {}
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TextWrite {
    Append,
    Replace,
}

impl TextWrite {
    fn apply(self, target: &mut String, text: &str) {
        if self == Self::Replace {
            target.clear();
        }
        target.push_str(text);
    }
}

fn mirror_thought(state: &mut TuiState, session_id: &str, update: &Value, write: TextWrite) {
    let Some(text) = update.get("content").and_then(message_text) else {
        return;
    };
    flush_worker_message_row(state, session_id);
    write.apply(&mut worker_buffer(state, session_id).thought, &text);
}

fn mirror_message(state: &mut TuiState, session_id: &str, update: &Value, write: TextWrite) {
    let id = update
        .get("messageId")
        .and_then(Value::as_str)
        .unwrap_or("");
    if matches!(update.get("content"), Some(Value::Null)) {
        retract_message(state, session_id, id);
        return;
    }
    let Some(text) = update.get("content").and_then(message_text) else {
        return;
    };
    flush_worker_thought_row(state, session_id);
    let continues_buffer = state
        .streaming
        .worker_streaming
        .get(session_id)
        .is_some_and(|buffer| {
            !buffer.assistant.is_empty()
                && (id.is_empty() || buffer.message_id.as_deref() == Some(id))
        });
    if continues_buffer {
        write.apply(&mut worker_buffer(state, session_id).assistant, &text);
        return;
    }
    if let Some(existing) = finished_message_mut(state, session_id, id) {
        write.apply(existing, &text);
        return;
    }
    flush_worker_message_row(state, session_id);
    match write {
        TextWrite::Append => {
            let buffer = worker_buffer(state, session_id);
            buffer.message_id = (!id.is_empty()).then(|| id.to_owned());
            buffer.assistant.push_str(&text);
        }
        TextWrite::Replace => push_finished_message(state, session_id, id, text),
    }
}

fn retract_message(state: &mut TuiState, session_id: &str, id: &str) {
    if let Some(buffer) = state
        .streaming
        .worker_streaming
        .get_mut(session_id)
        .filter(|buffer| id.is_empty() || buffer.message_id.as_deref() == Some(id))
    {
        buffer.assistant.clear();
        buffer.message_id = None;
    }
    if id.is_empty() {
        return;
    }
    let scoped = scoped_stream_key(session_id, id);
    if let Some(index) = state.streaming.message_positions.get(&scoped).copied() {
        state.remove_transcript_item(index);
    }
    state.streaming.message_positions.remove(&scoped);
}

fn finished_message_mut<'a>(
    state: &'a mut TuiState,
    session_id: &str,
    id: &str,
) -> Option<&'a mut String> {
    if id.is_empty() {
        return None;
    }
    let index = *state
        .streaming
        .message_positions
        .get(&scoped_stream_key(session_id, id))?;
    match state.streaming.transcript.get_mut(index)? {
        TranscriptItem::Assistant { text, .. } => Some(text),
        _ => None,
    }
}

fn push_finished_message(state: &mut TuiState, session_id: &str, id: &str, text: String) {
    let actor = named_row_actor(state, session_id);
    let index = state.streaming.transcript.len();
    state
        .streaming
        .transcript
        .push(TranscriptItem::Assistant { text, actor });
    if !id.is_empty() {
        state
            .streaming
            .message_positions
            .insert(scoped_stream_key(session_id, id), index);
    }
}

fn named_row_actor(state: &TuiState, session_id: &str) -> Option<String> {
    Some(worker_row_actor(state, session_id)).filter(|actor| !actor.is_empty())
}

fn tool_row_mut<'a>(
    state: &'a mut TuiState,
    scoped_call_id: &str,
) -> Option<&'a mut TranscriptItem> {
    state.streaming.transcript.iter_mut().rev().find(
        |item| matches!(item, TranscriptItem::Tool { call_id, .. } if call_id == scoped_call_id),
    )
}

fn mirror_tool_call(state: &mut TuiState, session_id: &str, update: &Value) {
    flush_worker_streaming(state, session_id);
    let call_id = update
        .get("toolCallId")
        .or_else(|| update.get("id"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let fallback_title = t!(app::TOOL_FALLBACK).into_owned();
    let title = patch_text_field(update, &["title", "name"], &fallback_title);
    let status = patch_text_field(update, &["status"], "pending");
    let removed = status.as_deref() == Some("deleted")
        || update.get("deleted").and_then(Value::as_bool) == Some(true);
    let scoped = scoped_stream_key(session_id, call_id);
    if removed && !call_id.is_empty() {
        remove_tool_call(state, &scoped);
        return;
    }
    let mut patch = patch_from_update(update);
    let terminals = std::mem::take(&mut patch.terminals);
    let existing = tool_row_mut(state, &scoped).filter(|_| !call_id.is_empty());
    if let Some(existing) = existing {
        apply_patch(existing, patch, title.as_deref(), status.as_deref());
    } else {
        let row = new_tool_row(
            scoped.clone(),
            title.unwrap_or(fallback_title),
            status.unwrap_or_else(|| "pending".to_owned()),
            named_row_actor(state, session_id),
            patch,
        );
        state.streaming.transcript.push(row);
    }
    link_terminal_calls(state, session_id, &scoped, &terminals);
}

fn new_tool_row(
    call_id: String,
    title: String,
    status: String,
    actor: Option<String>,
    patch: ToolDetailPatch,
) -> TranscriptItem {
    let mut output = String::new();
    if let Some(text) = patch.output_replace.as_deref() {
        replace_bounded(&mut output, text);
    }
    TranscriptItem::Tool {
        call_id,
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
    }
}

fn mirror_tool_content_chunk(state: &mut TuiState, session_id: &str, update: &Value) {
    let Some(call_id) = chunk_call_id(update) else {
        return;
    };
    let scoped = scoped_stream_key(session_id, &call_id);
    let mut patch = patch_from_chunk(update);
    let terminals = std::mem::take(&mut patch.terminals);
    if let Some(existing) = tool_row_mut(state, &scoped) {
        apply_patch(existing, patch, None, None);
        link_terminal_calls(state, session_id, &scoped, &terminals);
    }
}

pub(crate) fn flush_worker_thought_row(state: &mut TuiState, session_id: &str) {
    let Some(buffer) = state.streaming.worker_streaming.get_mut(session_id) else {
        return;
    };
    if buffer.thought.is_empty() {
        return;
    }
    let text = std::mem::take(&mut buffer.thought);
    let actor = if buffer.actor.is_empty() {
        worker_row_actor(state, session_id)
    } else {
        buffer.actor.clone()
    };
    let actor = if actor.is_empty() { None } else { Some(actor) };
    let expanded = state
        .streaming
        .expanded_streaming_thoughts
        .remove(session_id);
    let index = state.streaming.transcript.len();
    state
        .streaming
        .transcript
        .push(TranscriptItem::Thought { text, actor });
    if expanded {
        state.streaming.expanded_transcript_folds.insert(index);
    }
}

pub(crate) fn flush_worker_message_row(state: &mut TuiState, session_id: &str) {
    let Some(buffer) = state.streaming.worker_streaming.get_mut(session_id) else {
        return;
    };
    if buffer.assistant.is_empty() {
        return;
    }
    let text = std::mem::take(&mut buffer.assistant);
    let message_id = buffer.message_id.take();
    let actor = if buffer.actor.is_empty() {
        worker_row_actor(state, session_id)
    } else {
        buffer.actor.clone()
    };
    let actor = if actor.is_empty() { None } else { Some(actor) };
    let index = state.streaming.transcript.len();
    state
        .streaming
        .transcript
        .push(TranscriptItem::Assistant { text, actor });
    if let Some(id) = message_id
        && !id.is_empty()
    {
        state
            .streaming
            .message_positions
            .insert(scoped_stream_key(session_id, &id), index);
    }
}
