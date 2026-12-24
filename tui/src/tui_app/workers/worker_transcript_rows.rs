use crate::strings::app;
use crate::tui_app::state::{TranscriptItem, TuiState};
use crate::tui_app::state_updates::{apply_terminal_event, link_terminal_calls, message_text};

use rust_i18n::t;
use serde_json::Value;

pub(crate) fn scoped_stream_key(session_id: &str, item_id: &str) -> String {
    format!("{session_id}\u{1f}{item_id}")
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
    match kind {
        "agent_thought_chunk" | "agent_thought" => {
            let Some(text) = update.get("content").and_then(message_text) else {
                return;
            };
            let flush_message = state
                .streaming
                .worker_streaming
                .get(session_id)
                .is_some_and(|buffer| !buffer.assistant.is_empty());
            if flush_message {
                flush_worker_message_row(state, session_id);
            }
            let buffer = worker_buffer(state, session_id);
            if kind == "agent_thought" {
                buffer.thought = text;
            } else {
                buffer.thought.push_str(&text);
            }
        }
        "agent_message_chunk" | "agent_message" => {
            let id = update
                .get("messageId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            if matches!(update.get("content"), Some(Value::Null)) {
                let mut clear_buffer = false;
                if let Some(buffer) = state.streaming.worker_streaming.get_mut(session_id)
                    && (id.is_empty() || buffer.message_id.as_deref() == Some(id.as_str()))
                {
                    buffer.assistant.clear();
                    buffer.message_id = None;
                    clear_buffer = true;
                }
                if clear_buffer {
                    state.streaming.worker_streaming.remove(session_id);
                }
                if !id.is_empty() {
                    let scoped = scoped_stream_key(session_id, &id);
                    if let Some(index) = state.streaming.message_positions.get(&scoped).copied() {
                        state.remove_transcript_item(index);
                    }
                    state.streaming.message_positions.remove(&scoped);
                }
                return;
            }
            let Some(text) = update.get("content").and_then(message_text) else {
                return;
            };
            let flush_thought = state
                .streaming
                .worker_streaming
                .get(session_id)
                .is_some_and(|buffer| !buffer.thought.is_empty());
            if flush_thought {
                flush_worker_thought_row(state, session_id);
            }
            let scoped = scoped_stream_key(session_id, &id);
            let same_stream = state
                .streaming
                .worker_streaming
                .get(session_id)
                .is_some_and(|buffer| {
                    !buffer.assistant.is_empty()
                        && (id.is_empty() || buffer.message_id.as_deref() == Some(id.as_str()))
                });
            if kind == "agent_message_chunk" {
                if same_stream {
                    let buffer = worker_buffer(state, session_id);
                    buffer.assistant.push_str(&text);
                    return;
                }
                if !id.is_empty()
                    && let Some(index) = state.streaming.message_positions.get(&scoped).copied()
                    && let Some(TranscriptItem::Assistant { text: existing, .. }) =
                        state.streaming.transcript.get_mut(index)
                {
                    existing.push_str(&text);
                    return;
                }
                flush_worker_message_row(state, session_id);
                let buffer = worker_buffer(state, session_id);
                buffer.message_id = (!id.is_empty()).then_some(id);
                buffer.assistant.push_str(&text);
                return;
            }
            if same_stream {
                let buffer = worker_buffer(state, session_id);
                buffer.assistant = text;
                return;
            }
            if !id.is_empty()
                && let Some(index) = state.streaming.message_positions.get(&scoped).copied()
                && let Some(TranscriptItem::Assistant { text: existing, .. }) =
                    state.streaming.transcript.get_mut(index)
            {
                *existing = text;
                return;
            }
            flush_worker_message_row(state, session_id);
            let actor = worker_row_actor(state, session_id);
            let actor = if actor.is_empty() { None } else { Some(actor) };
            let index = state.streaming.transcript.len();
            state
                .streaming
                .transcript
                .push(TranscriptItem::Assistant { text, actor });
            if !id.is_empty() {
                state.streaming.message_positions.insert(scoped, index);
            }
        }
        "tool_call" | "tool_call_update" => {
            flush_worker_streaming(state, session_id);
            let call_id = update
                .get("toolCallId")
                .or_else(|| update.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let fallback_title = t!(app::TOOL_FALLBACK).into_owned();
            let title = crate::tui_app::tool_detail::patch_text_field(
                update,
                &["title", "name"],
                &fallback_title,
            );
            let status =
                crate::tui_app::tool_detail::patch_text_field(update, &["status"], "pending");
            let removed = status.as_deref() == Some("deleted")
                || update.get("deleted").and_then(Value::as_bool) == Some(true);
            let scoped = scoped_stream_key(session_id, call_id);
            if removed && !call_id.is_empty() {
                state.streaming.transcript.retain(|item| {
                    !matches!(item, TranscriptItem::Tool { call_id: cid, .. } if cid == &scoped)
                });
                state.streaming.expanded_tool_cards.remove(&scoped);
                if state.streaming.focused_tool_card.as_deref() == Some(scoped.as_str()) {
                    state.streaming.focused_tool_card = None;
                }
                return;
            }
            let patch = crate::tui_app::tool_detail::patch_from_update(update);
            let terminals = patch.terminals.clone();
            if !call_id.is_empty()
                && let Some(existing) = state.streaming.transcript.iter_mut().rev().find(
                    |item| matches!(item, TranscriptItem::Tool { call_id: cid, .. } if cid == &scoped),
                )
            {
                crate::tui_app::tool_detail::apply_patch(
                    existing,
                    patch,
                    title.as_deref(),
                    status.as_deref(),
                );
                link_terminal_calls(state, session_id, &scoped, &terminals);
                return;
            }
            let actor = worker_row_actor(state, session_id);
            let actor = if actor.is_empty() { None } else { Some(actor) };
            let mut output = String::new();
            if let Some(text) = patch.output_replace.as_deref() {
                crate::tui_app::tool_detail::replace_bounded(&mut output, text);
            }
            state.streaming.transcript.push(TranscriptItem::Tool {
                call_id: scoped.clone(),
                title: title.unwrap_or_else(|| t!(app::TOOL_FALLBACK).into_owned()),
                status: status.unwrap_or_else(|| "pending".to_owned()),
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
            link_terminal_calls(state, session_id, &scoped, &terminals);
        }
        "terminal_update" | "terminal_output_chunk" => {
            apply_terminal_event(state, session_id, update);
        }
        "tool_call_content_chunk" => {
            let Some(call_id) = crate::tui_app::tool_detail::chunk_call_id(update) else {
                return;
            };
            let scoped = scoped_stream_key(session_id, &call_id);
            let patch = crate::tui_app::tool_detail::patch_from_chunk(update);
            let terminals = patch.terminals.clone();
            if let Some(existing) = state.streaming.transcript.iter_mut().rev().find(
                |item| matches!(item, TranscriptItem::Tool { call_id: cid, .. } if cid == &scoped),
            ) {
                crate::tui_app::tool_detail::apply_patch(existing, patch, None, None);
                link_terminal_calls(state, session_id, &scoped, &terminals);
            }
        }
        _ => {}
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
