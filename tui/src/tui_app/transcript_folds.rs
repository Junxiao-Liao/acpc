use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::selection::RenderedLine;
use crate::tui_app::state::{TranscriptItem, TuiState};
use crate::tui_app::theme::{
    accent_style, err_color, ok_color, text_muted_color, text_muted_style, tool_color,
};
use crate::tui_app::worker_display::worker_anchor_lines;

#[derive(Clone, Copy, PartialEq, Eq)]
enum FoldKind {
    Thought,
    SearchTool,
}

pub fn append_transcript_items(
    lines: &mut Vec<RenderedLine>,
    code_blocks: &mut Vec<String>,
    state: &TuiState,
    item_lines: &[Vec<RenderedLine>],
    item_blocks: &[Vec<String>],
    wrap_width: usize,
) {
    let mut index = 0usize;
    while index < state.transcript.len() {
        if let Some(kind) = fold_kind(&state.transcript[index]) {
            let actor = item_actor(&state.transcript[index]);
            let mut end = index + 1;
            while end < state.transcript.len()
                && fold_kind(&state.transcript[end]) == Some(kind)
                && item_actor(&state.transcript[end]) == actor
            {
                end += 1;
            }
            let count = end - index;
            let foldable = match kind {
                FoldKind::Thought => count >= 1,
                FoldKind::SearchTool => count >= 2,
            };
            if foldable && !state.full_detail {
                let expanded = state.expanded_transcript_folds.contains(&index);
                lines.push(fold_summary_line(
                    kind,
                    &state.transcript[index..end],
                    index,
                    expanded,
                ));
                if expanded {
                    for item_index in index..end {
                        append_block(
                            lines,
                            code_blocks,
                            item_lines[item_index].clone(),
                            item_blocks[item_index].clone(),
                        );
                    }
                }
                index = end;
                continue;
            }
        }
        if matches!(state.transcript[index], TranscriptItem::WorkerAnchor(_)) {
            let mut end = index + 1;
            while end < state.transcript.len()
                && matches!(state.transcript[end], TranscriptItem::WorkerAnchor(_))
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
    let entries: Vec<(usize, String)> = state.transcript[start..end]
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
        TranscriptItem::Thought { actor, .. } | TranscriptItem::Tool { actor, .. } => {
            actor.as_deref()
        }
        _ => None,
    }
}

fn fold_kind(item: &TranscriptItem) -> Option<FoldKind> {
    match item {
        TranscriptItem::Thought { .. } => Some(FoldKind::Thought),
        TranscriptItem::Tool { title, .. } if is_search_tool(title) => Some(FoldKind::SearchTool),
        _ => None,
    }
}

fn is_search_tool(title: &str) -> bool {
    let lower = title.to_ascii_lowercase();
    lower
        .split(|ch: char| !ch.is_ascii_alphabetic())
        .any(|token| {
            matches!(
                token,
                "read" | "search" | "grep" | "glob" | "find" | "list" | "ls"
            )
        })
}

fn fold_summary_line(
    kind: FoldKind,
    items: &[TranscriptItem],
    key: usize,
    expanded: bool,
) -> RenderedLine {
    let count = items.len();
    let toggle = if expanded {
        t!(app::FOLD_COLLAPSE)
    } else {
        t!(app::FOLD_EXPAND)
    };
    let (glyph, glyph_color, summary) = match kind {
        FoldKind::Thought => {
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
                .filter(|actor| !actor.is_empty());
            let summary = if count == 1 {
                match actor {
                    Some(actor) => {
                        t!(app::FOLD_THINKING_ACTOR, actor = actor, lines = line_count).into_owned()
                    }
                    None => t!(app::FOLD_THINKING, lines = line_count).into_owned(),
                }
            } else {
                t!(app::FOLD_THOUGHT_BLOCKS, count = count, lines = line_count).into_owned()
            };
            ("▸", text_muted_color(), summary)
        }
        FoldKind::SearchTool => {
            let mut done = 0usize;
            let mut failed = 0usize;
            let mut cancelled = 0usize;
            let mut running = 0usize;
            let mut waiting = 0usize;
            for item in items {
                if let TranscriptItem::Tool { status, .. } = item {
                    match status.as_str() {
                        "completed" | "done" | "ok" => done += 1,
                        "failed" | "error" => failed += 1,
                        "cancelled" => cancelled += 1,
                        "waiting" | "pending" | "queued" => waiting += 1,
                        _ => running += 1,
                    }
                }
            }
            let (glyph, color) = if failed > 0 {
                ("×", err_color())
            } else if cancelled > 0 {
                ("⊘", crate::tui_app::theme::warn_color())
            } else if running > 0 {
                ("●", tool_color())
            } else if waiting > 0 {
                ("◌", text_muted_color())
            } else {
                ("✓", ok_color())
            };
            let mut parts = vec![t!(app::FOLD_TOOLS, count = count).into_owned()];
            if done > 0 {
                parts.push(t!(app::FOLD_DONE, count = done).into_owned());
            }
            if running > 0 {
                parts.push(t!(app::FOLD_RUNNING, count = running).into_owned());
            }
            if waiting > 0 {
                parts.push(t!(app::FOLD_WAITING, count = waiting).into_owned());
            }
            if failed > 0 {
                parts.push(t!(app::FOLD_FAILED, count = failed).into_owned());
            }
            if cancelled > 0 {
                parts.push(t!(app::FOLD_CANCELLED, count = cancelled).into_owned());
            }
            (glyph, color, parts.join(" · "))
        }
    };
    let mut actors: Vec<&str> = Vec::new();
    for item in items {
        let actor = match item {
            TranscriptItem::Thought { actor, .. } | TranscriptItem::Tool { actor, .. } => {
                actor.as_deref()
            }
            _ => None,
        };
        if let Some(actor) = actor.filter(|a| !a.is_empty())
            && !actors.contains(&actor)
        {
            actors.push(actor);
        }
    }
    let mut spans = vec![
        Span::styled(format!("  {glyph} "), Style::default().fg(glyph_color)),
        Span::styled(
            summary.clone(),
            text_muted_style().add_modifier(if kind == FoldKind::Thought {
                Modifier::ITALIC
            } else {
                Modifier::empty()
            }),
        ),
    ];
    if !actors.is_empty() {
        spans.push(Span::styled(
            format!(" · {}", actors.join(", ")),
            Style::default().fg(crate::tui_app::theme::text_faint_color()),
        ));
    }
    spans.push(Span::styled(format!("  {toggle}"), accent_style()));
    RenderedLine::plain(Line::from(spans), summary, 4, None).with_fold_key(key)
}
