use ratatui::style::{Modifier, Style};
use ratatui::text::Span;
use rust_i18n::t;

use super::transcript_blocks::{ToolLine, ToolLineKind};
use crate::strings::app;
use crate::tui_app::markdown::{render_markdown_wrapped, wrap_source_plain};
use crate::tui_app::selection::RenderedLine;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{text_faint_color, text_muted_style};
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
        for raw in diff.patch.lines() {
            let line = crate::tui_app::text_sanitize::sanitize_terminal_text(raw);
            let kind = if line.starts_with("+++")
                || line.starts_with("---")
                || line.starts_with("@@")
                || line.starts_with("diff ")
                || line.starts_with("index ")
            {
                ToolLineKind::DiffMeta
            } else if line.starts_with('+') {
                ToolLineKind::DiffAdd
            } else if line.starts_with('-') {
                ToolLineKind::DiffRemove
            } else {
                ToolLineKind::Output
            };
            lines.push(ToolLine { text: line, kind });
        }
        return lines;
    }
    let old_lines: Vec<&str> = diff.old_text.lines().collect();
    let new_lines: Vec<&str> = diff.new_text.lines().collect();
    let mut prefix = 0usize;
    while prefix < old_lines.len().min(new_lines.len()) && old_lines[prefix] == new_lines[prefix] {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while suffix
        < old_lines
            .len()
            .saturating_sub(prefix)
            .min(new_lines.len().saturating_sub(prefix))
        && old_lines[old_lines.len() - 1 - suffix] == new_lines[new_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let old_end = old_lines.len().saturating_sub(suffix);
    let new_end = new_lines.len().saturating_sub(suffix);
    let changed = old_end
        .saturating_sub(prefix)
        .max(new_end.saturating_sub(prefix));
    for index in 0..changed {
        if prefix + index < old_end {
            lines.push(ToolLine {
                text: format!(
                    "- {}",
                    crate::tui_app::text_sanitize::sanitize_terminal_text(
                        old_lines[prefix + index]
                    )
                ),
                kind: ToolLineKind::DiffRemove,
            });
        }
        if prefix + index < new_end {
            lines.push(ToolLine {
                text: format!(
                    "+ {}",
                    crate::tui_app::text_sanitize::sanitize_terminal_text(
                        new_lines[prefix + index]
                    )
                ),
                kind: ToolLineKind::DiffAdd,
            });
        }
    }
    lines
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
    for key in state.worker_tree_keys() {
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
    for raw in text.lines() {
        let chunks = wrap_source_plain(raw, wrap_width.saturating_sub(4).max(8));
        for (idx, chunk) in chunks.into_iter().enumerate() {
            lines.push(RenderedLine::from_styled_spans(
                4,
                vec![
                    Span::styled("  │ ", Style::default().fg(text_faint_color())),
                    Span::styled(chunk, text_muted_style().add_modifier(Modifier::ITALIC)),
                ],
                (idx > 0).then_some(""),
            ));
        }
    }
}

fn append_live_assistant(
    lines: &mut Vec<RenderedLine>,
    code_blocks: &mut Vec<String>,
    wrap_width: usize,
    text: &str,
    actor: Option<&str>,
) {
    if let Some(actor) = actor.filter(|actor| !actor.is_empty()) {
        lines.push(RenderedLine::from_styled_spans(
            2,
            vec![
                Span::styled("  ", Style::default().fg(text_faint_color())),
                Span::styled(actor.to_owned(), Style::default().fg(text_faint_color())),
            ],
            None,
        ));
    }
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
