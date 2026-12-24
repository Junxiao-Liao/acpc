use serde_json::Value;

use super::tool_calls::find_tool_call_in_current_binding;
use crate::tui_app::state::{TerminalStream, TranscriptItem, TuiState};
use crate::tui_app::tool_detail::{
    TOOL_OUTPUT_CAP, TerminalEventPatch, ToolDetailPatch, apply_patch, patch_from_terminal_event,
    tool_status_is_active,
};

struct TerminalSnapshot {
    command: Option<String>,
    output: Option<String>,
    exit_code: Option<i32>,
    exited: bool,
}

fn terminal_lookup_key(scope: &str, terminal_id: &str) -> String {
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
        if let Some(snapshot) = terminal_snapshot(state, &key) {
            apply_terminal_snapshot_to_tool(state, call_id, snapshot);
        }
    }
}

pub(crate) fn apply_terminal_event(state: &mut TuiState, scope: &str, update: &Value) -> bool {
    let Some(patch) = patch_from_terminal_event(update) else {
        return false;
    };
    let key = terminal_lookup_key(scope, &patch.terminal_id);
    let fallback_call_id = if scope.is_empty() {
        patch.terminal_id.clone()
    } else {
        key.clone()
    };
    merge_terminal_patch(
        state
            .streaming
            .terminal_streams
            .entry(key.clone())
            .or_default(),
        patch,
    );
    let Some(snapshot) = terminal_snapshot(state, &key) else {
        return true;
    };
    let call_id = state
        .streaming
        .terminal_tool_calls
        .get(&key)
        .cloned()
        .unwrap_or(fallback_call_id);
    if apply_terminal_snapshot_to_tool(state, &call_id, snapshot) {
        state.bump_transcript();
    }
    true
}

fn merge_terminal_patch(stream: &mut TerminalStream, patch: TerminalEventPatch) {
    if patch.command.is_some() {
        stream.command = patch.command;
    }
    if let Some(bytes) = patch.output_replace {
        stream.output.clear();
        append_bounded_bytes(&mut stream.output, &bytes);
        stream.has_output = true;
    }
    if let Some(bytes) = patch.output_append {
        append_bounded_bytes(&mut stream.output, &bytes);
        stream.has_output = true;
    }
    if patch.exit_code.is_some() {
        stream.exit_code = patch.exit_code;
    }
    if let Some(exited) = patch.exited {
        stream.exited = exited;
        if !exited {
            stream.exit_code = None;
        }
    }
}

fn terminal_snapshot(state: &TuiState, key: &str) -> Option<TerminalSnapshot> {
    state
        .streaming
        .terminal_streams
        .get(key)
        .map(|stream| TerminalSnapshot {
            command: stream.command.clone(),
            output: stream
                .has_output
                .then(|| String::from_utf8_lossy(&stream.output).into_owned()),
            exit_code: stream.exit_code,
            exited: stream.exited,
        })
}

fn apply_terminal_snapshot_to_tool(
    state: &mut TuiState,
    call_id: &str,
    snapshot: TerminalSnapshot,
) -> bool {
    let Some(existing) = find_tool_call_in_current_binding(state, call_id) else {
        return false;
    };
    let finishes_active_tool = snapshot.exited
        && matches!(
            &*existing,
            TranscriptItem::Tool { status, .. } if tool_status_is_active(status)
        );
    let status = finishes_active_tool.then_some(match snapshot.exit_code {
        Some(0) | None => "completed",
        Some(_) => "failed",
    });
    apply_patch(
        existing,
        ToolDetailPatch {
            command: snapshot.command,
            output_replace: snapshot.output,
            exit_code: snapshot.exit_code,
            ..ToolDetailPatch::default()
        },
        None,
        status,
    );
    true
}

fn append_bounded_bytes(output: &mut Vec<u8>, addition: &[u8]) {
    let remaining = TOOL_OUTPUT_CAP.saturating_sub(output.len());
    output.extend_from_slice(addition.get(..remaining).unwrap_or(addition));
}
