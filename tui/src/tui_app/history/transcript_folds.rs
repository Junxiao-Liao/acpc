use ratatui::style::{Modifier, Style};
use ratatui::text::Span;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::board_summary::swarm_lines;
use crate::tui_app::render_transcript::end_compact_rows;
use crate::tui_app::research_card::research_card;
use crate::tui_app::selection::RenderedLine;
use crate::tui_app::state::{TranscriptItem, TuiState};
use crate::tui_app::theme::{text_muted_color, text_muted_style};
use crate::tui_app::worker_display::worker_anchor_lines;
use crate::tui_app::worker_message_lines::worker_message_lines;

pub(crate) fn append_transcript_items(
    lines: &mut Vec<RenderedLine>,
    code_blocks: &mut Vec<String>,
    state: &TuiState,
    item_lines: &[Vec<RenderedLine>],
    item_blocks: &[Vec<String>],
    wrap_width: usize,
) {
    let full_detail = state.streaming.full_detail;
    let mut next_index = 0usize;
    for group in state
        .streaming
        .transcript
        .chunk_by(|left, right| shares_fold_group(left, right, full_detail))
    {
        let range = next_index..next_index + group.len();
        next_index = range.end;
        let blocks = item_lines
            .get(range.clone())
            .unwrap_or_default()
            .iter()
            .zip(item_blocks.get(range.clone()).unwrap_or_default());
        match group {
            [
                TranscriptItem::WorkerAnchor(_) | TranscriptItem::Swarm(_),
                ..,
            ] => {
                append_worker_anchors(lines, state, group, wrap_width);
            }
            [TranscriptItem::WorkerMessage(report), ..] => {
                let message = worker_message_lines(state, report, range.start, wrap_width);
                append_block(lines, code_blocks, &message.lines, &message.code_blocks);
            }
            [TranscriptItem::Research(turn_id), ..] => {
                end_compact_rows(lines);
                let card = research_card(state, *turn_id, wrap_width);
                append_block(lines, code_blocks, &card.lines, &card.code_blocks);
            }
            [TranscriptItem::Thought { .. }, ..] if !full_detail => {
                let key = range.start;
                let expanded = { range }.any(|item_index| {
                    state
                        .streaming
                        .expanded_transcript_folds
                        .contains(&item_index)
                });
                let show_actor = state.delegates_work();
                lines.push(thought_fold_summary(group, key, expanded, show_actor));
                if expanded {
                    for (block_lines, block_code) in blocks {
                        let body_lines = block_lines.get(1..).unwrap_or_default();
                        append_block(lines, code_blocks, body_lines, block_code);
                    }
                }
            }
            _ => {
                if !matches!(group, [TranscriptItem::Tool(_), ..]) {
                    end_compact_rows(lines);
                }
                for (block_lines, block_code) in blocks {
                    append_block(lines, code_blocks, block_lines, block_code);
                }
            }
        }
    }
}

fn shares_fold_group(left: &TranscriptItem, right: &TranscriptItem, full_detail: bool) -> bool {
    match (left, right) {
        (
            TranscriptItem::WorkerAnchor(_) | TranscriptItem::Swarm(_),
            TranscriptItem::WorkerAnchor(_) | TranscriptItem::Swarm(_),
        ) => true,
        (
            TranscriptItem::Thought { actor: left, .. },
            TranscriptItem::Thought { actor: right, .. },
        ) => !full_detail && left == right,
        _ => false,
    }
}

fn append_worker_anchors(
    lines: &mut Vec<RenderedLine>,
    state: &TuiState,
    anchors: &[TranscriptItem],
    wrap_width: usize,
) {
    for anchor in anchors {
        match anchor {
            TranscriptItem::WorkerAnchor(session_id) => {
                lines.extend(worker_anchor_lines(state, session_id, wrap_width));
            }
            TranscriptItem::Swarm(name) => lines.extend(swarm_lines(state, name, wrap_width)),
            _ => {}
        }
    }
}

fn append_block(
    lines: &mut Vec<RenderedLine>,
    code_blocks: &mut Vec<String>,
    block_lines: &[RenderedLine],
    blocks: &[String],
) {
    let offset = code_blocks.len();
    code_blocks.extend_from_slice(blocks);
    lines.extend(block_lines.iter().cloned().map(|mut line| {
        if let Some(block_idx) = line.copy_block.as_mut() {
            *block_idx += offset;
        }
        line
    }));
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
        Some(actor) => t!(app::THINKING_ACTOR, actor = actor).into_owned(),
        None => t!(app::THINKING).into_owned(),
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
