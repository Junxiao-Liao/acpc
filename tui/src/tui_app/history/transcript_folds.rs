use ratatui::style::{Modifier, Style};
use ratatui::text::Span;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::selection::RenderedLine;
use crate::tui_app::state::{TranscriptItem, TuiState};
use crate::tui_app::theme::{text_muted_color, text_muted_style};
use crate::tui_app::worker_display::worker_anchor_lines;

pub(crate) fn append_transcript_items(
    lines: &mut Vec<RenderedLine>,
    code_blocks: &mut Vec<String>,
    state: &TuiState,
    item_lines: &[Vec<RenderedLine>],
    item_blocks: &[Vec<String>],
    wrap_width: usize,
) {
    let mut index = 0usize;
    while index < state.streaming.transcript.len() {
        if matches!(
            state.streaming.transcript[index],
            TranscriptItem::Thought { .. }
        ) {
            let actor = item_actor(&state.streaming.transcript[index]);
            let mut end = index + 1;
            while end < state.streaming.transcript.len()
                && matches!(
                    state.streaming.transcript[end],
                    TranscriptItem::Thought { .. }
                )
                && item_actor(&state.streaming.transcript[end]) == actor
            {
                end += 1;
            }
            if !state.streaming.full_detail {
                let expanded = (index..end).any(|item_index| {
                    state
                        .streaming
                        .expanded_transcript_folds
                        .contains(&item_index)
                });
                lines.push(thought_fold_summary(
                    &state.streaming.transcript[index..end],
                    index,
                    expanded,
                    state.session.orchestration.is_some(),
                ));
                if expanded {
                    for item_index in index..end {
                        let mut block_lines = item_lines[item_index].clone();
                        if !block_lines.is_empty() {
                            block_lines.remove(0);
                        }
                        append_block(
                            lines,
                            code_blocks,
                            block_lines,
                            item_blocks[item_index].clone(),
                        );
                    }
                }
                index = end;
                continue;
            }
        }
        if matches!(
            state.streaming.transcript[index],
            TranscriptItem::WorkerAnchor(_)
        ) {
            let mut end = index + 1;
            while end < state.streaming.transcript.len()
                && matches!(
                    state.streaming.transcript[end],
                    TranscriptItem::WorkerAnchor(_)
                )
            {
                end += 1;
            }
            append_worker_anchor_group(lines, state, index, end, wrap_width);
            index = end;
            continue;
        }
        append_block(
            lines,
            code_blocks,
            item_lines[index].clone(),
            item_blocks[index].clone(),
        );
        index += 1;
    }
}

fn append_worker_anchor_group(
    lines: &mut Vec<RenderedLine>,
    state: &TuiState,
    start: usize,
    end: usize,
    wrap_width: usize,
) {
    let entries: Vec<(usize, String)> = state.streaming.transcript[start..end]
        .iter()
        .enumerate()
        .filter_map(|(offset, item)| match item {
            TranscriptItem::WorkerAnchor(session_id) => Some((start + offset, session_id.clone())),
            _ => None,
        })
        .collect();
    for (_, session_id) in &entries {
        lines.extend(worker_anchor_lines(state, session_id, wrap_width));
    }
}

fn append_block(
    lines: &mut Vec<RenderedLine>,
    code_blocks: &mut Vec<String>,
    block_lines: Vec<RenderedLine>,
    blocks: Vec<String>,
) {
    let offset = code_blocks.len();
    code_blocks.extend(blocks);
    lines.extend(block_lines.into_iter().map(|mut line| {
        if let Some(block_idx) = line.copy_block.as_mut() {
            *block_idx += offset;
        }
        line
    }));
}

fn item_actor(item: &TranscriptItem) -> Option<&str> {
    match item {
        TranscriptItem::Thought { actor, .. } => actor.as_deref(),
        _ => None,
    }
}

fn thought_fold_summary(
    items: &[TranscriptItem],
    key: usize,
    expanded: bool,
    show_actor: bool,
) -> RenderedLine {
    let disclosure = if expanded { "▾" } else { "▸" };
    let line_count: usize = items
        .iter()
        .map(|item| match item {
            TranscriptItem::Thought { text, .. } => text.lines().count().max(1),
            _ => 1,
        })
        .sum();
    let actor = items
        .iter()
        .find_map(|item| match item {
            TranscriptItem::Thought { actor, .. } => actor.clone(),
            _ => None,
        })
        .filter(|actor| show_actor && !actor.is_empty());
    let mut summary = match actor.as_deref() {
        Some(actor) => t!(app::FOLD_THINKING_ACTOR, actor = actor).into_owned(),
        None => t!(app::FOLD_THINKING).into_owned(),
    };
    if !expanded {
        summary.push_str(" (");
        summary.push_str(&line_count_label(line_count));
        summary.push(')');
    }
    RenderedLine::from_styled_spans(
        4,
        vec![
            Span::styled(
                format!("  {disclosure} "),
                Style::default().fg(text_muted_color()),
            ),
            Span::styled(summary, text_muted_style().add_modifier(Modifier::ITALIC)),
        ],
        None,
    )
    .with_fold_key(key)
}

pub(crate) fn line_count_label(count: usize) -> String {
    if count == 1 {
        t!(app::LINE_COUNT_ONE).into_owned()
    } else {
        t!(app::LINE_COUNT_N, count = count).into_owned()
    }
}
