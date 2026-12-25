use ratatui::style::{Modifier, Style};
use ratatui::text::Span;
use rust_i18n::t;

use super::render_transcript::shared_edge_lengths;
use super::tool_card::{ToolLine, ToolLineKind};
use super::transcript_blocks::{assistant_actor_line, end_compact_rows, thought_body_lines};
use crate::strings::app;
use crate::tui_app::markdown::render_markdown_wrapped;
use crate::tui_app::selection::RenderedLine;
use crate::tui_app::state::TuiState;
use crate::tui_app::text_sanitize::sanitize_terminal_text;
use crate::tui_app::theme::text_faint_color;
use crate::tui_app::transcript_folds::line_count_label;

pub(super) fn diff_detail_lines(diff: &crate::tui_app::state::ToolDiff) -> Vec<ToolLine> {
    let header = if diff.path.is_empty() {
        t!(app::TOOL_DIFF).into_owned()
    } else {
        t!(app::TOOL_DIFF_HEADER, path = diff.path.as_str()).into_owned()
    };
    let mut lines = vec![ToolLine {
        text: header,
        kind: ToolLineKind::DiffMeta,
    }];
    if !diff.patch.is_empty() {
        lines.extend(diff.patch.lines().map(patch_line));
        return lines;
    }
    let old_lines: Vec<&str> = diff.old_text.lines().collect();
    let new_lines: Vec<&str> = diff.new_text.lines().collect();
    let (prefix, suffix) = shared_edge_lengths(&old_lines, &new_lines);
    let removed = old_lines
        .get(prefix..old_lines.len() - suffix)
        .unwrap_or_default();
    let added = new_lines
        .get(prefix..new_lines.len() - suffix)
        .unwrap_or_default();
    for index in 0..removed.len().max(added.len()) {
        if let Some(line) = removed.get(index) {
            lines.push(ToolLine {
                text: format!("- {}", sanitize_terminal_text(line)),
                kind: ToolLineKind::DiffRemove,
            });
        }
        if let Some(line) = added.get(index) {
            lines.push(ToolLine {
                text: format!("+ {}", sanitize_terminal_text(line)),
                kind: ToolLineKind::DiffAdd,
            });
        }
    }
    lines
}

fn patch_line(raw: &str) -> ToolLine {
    let text = sanitize_terminal_text(raw);
    let is_meta = ["+++", "---", "@@", "diff ", "index "]
        .iter()
        .any(|marker| text.starts_with(marker));
    let kind = if is_meta {
        ToolLineKind::DiffMeta
    } else if text.starts_with('+') {
        ToolLineKind::DiffAdd
    } else if text.starts_with('-') {
        ToolLineKind::DiffRemove
    } else {
        ToolLineKind::Output
    };
    ToolLine { text, kind }
}

pub(super) fn concise_detail_indices(lines: &[ToolLine], status: &str) -> Vec<usize> {
    const LIMIT: usize = 5;
    let total = lines.len();
    if total <= LIMIT {
        return (0..total).collect();
    }
    let mut selected = Vec::new();
    if crate::tui_app::tool_detail::tool_status_is_failure(status) {
        for (index, line) in lines.iter().enumerate() {
            let lower = line.text.to_ascii_lowercase();
            if ["error", "failed", "failure", "panic", "exception", "stderr"]
                .iter()
                .any(|needle| lower.contains(needle))
            {
                selected.push(index);
                if selected.len() == LIMIT {
                    break;
                }
            }
        }
        for index in (total.saturating_sub(LIMIT)..total).rev() {
            if selected.len() == LIMIT {
                break;
            }
            if !selected.contains(&index) {
                selected.push(index);
            }
        }
    } else if crate::tui_app::tool_detail::tool_status_is_active(status) {
        selected.extend(total.saturating_sub(LIMIT)..total);
    } else {
        selected.extend(0..2.min(total));
        selected.extend(total.saturating_sub(3)..total);
    }
    selected.sort_unstable();
    selected.dedup();
    selected
}

pub(super) fn append_streaming(
    state: &TuiState,
    wrap_width: usize,
    lines: &mut Vec<RenderedLine>,
    code_blocks: &mut Vec<String>,
) {
    let stream_actor = state
        .streaming
        .streaming_actor
        .clone()
        .or_else(|| crate::tui_app::worker_display::active_actor_label(state));
    if !state.streaming.streaming_thought.is_empty() {
        append_live_thought(
            state,
            lines,
            wrap_width,
            &state.streaming.streaming_thought,
            stream_actor.as_deref(),
            "",
        );
    }
    if !state.streaming.streaming_assistant.is_empty() {
        append_live_assistant(
            lines,
            code_blocks,
            wrap_width,
            &state.streaming.streaming_assistant,
            stream_actor.as_deref(),
        );
    }
    let mut ordered_sessions = Vec::new();
    for key in state.workers_in_start_order() {
        if let Some(node) = state.streaming.workers.get(&key)
            && state
                .streaming
                .worker_streaming
                .contains_key(&node.session_id)
            && !ordered_sessions.contains(&node.session_id)
        {
            ordered_sessions.push(node.session_id.clone());
        }
    }
    for session_id in state.streaming.worker_streaming.keys() {
        if !ordered_sessions.contains(session_id) {
            ordered_sessions.push(session_id.clone());
        }
    }
    for session_id in ordered_sessions {
        let Some(buffer) = state.streaming.worker_streaming.get(&session_id) else {
            continue;
        };
        let actor = if buffer.actor.is_empty() {
            crate::tui_app::worker_transcript_rows::worker_row_actor(state, &session_id)
        } else {
            buffer.actor.clone()
        };
        if !buffer.thought.is_empty() {
            append_live_thought(
                state,
                lines,
                wrap_width,
                &buffer.thought,
                Some(actor.as_str()),
                &session_id,
            );
        }
        if !buffer.assistant.is_empty() {
            append_live_assistant(
                lines,
                code_blocks,
                wrap_width,
                &buffer.assistant,
                Some(actor.as_str()),
            );
        }
    }
}

fn append_live_thought(
    state: &TuiState,
    lines: &mut Vec<RenderedLine>,
    wrap_width: usize,
    text: &str,
    actor: Option<&str>,
    key: &str,
) {
    let expanded =
        state.streaming.full_detail || state.streaming.expanded_streaming_thoughts.contains(key);
    let show_actor = state.session.orchestration.is_some();
    let actor = actor.filter(|actor| show_actor && !actor.is_empty());
    let mut label = match actor {
        Some(actor) => t!(app::THINKING_STREAMING_ACTOR, actor = actor).into_owned(),
        None => t!(app::THINKING_STREAMING).into_owned(),
    };
    if !expanded {
        label.push_str(" (");
        label.push_str(&line_count_label(text.lines().count().max(1)));
        label.push(')');
    }
    let disclosure = if expanded { "▾" } else { "▸" };
    lines.push(
        RenderedLine::from_styled_spans(
            4,
            vec![
                Span::styled(
                    format!("  {disclosure} "),
                    Style::default().fg(text_faint_color()),
                ),
                Span::styled(
                    label,
                    Style::default()
                        .fg(text_faint_color())
                        .add_modifier(Modifier::ITALIC),
                ),
            ],
            None,
        )
        .with_streaming_thought_key(key),
    );
    if !expanded {
        return;
    }
    lines.extend(thought_body_lines(text, wrap_width));
}

fn append_live_assistant(
    lines: &mut Vec<RenderedLine>,
    code_blocks: &mut Vec<String>,
    wrap_width: usize,
    text: &str,
    actor: Option<&str>,
) {
    end_compact_rows(lines);
    lines.extend(
        actor
            .filter(|actor| !actor.is_empty())
            .map(assistant_actor_line),
    );
    let offset = code_blocks.len();
    let mut md = render_markdown_wrapped(text, wrap_width);
    for rendered in &mut md.lines {
        if let Some(block_idx) = rendered.copy_block.as_mut() {
            *block_idx += offset;
        }
    }
    code_blocks.extend(md.code_blocks);
    lines.extend(md.lines);
}
