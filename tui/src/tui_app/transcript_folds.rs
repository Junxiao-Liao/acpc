use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::tui_app::selection::RenderedLine;
use crate::tui_app::state::{TranscriptItem, TuiState};
use crate::tui_app::theme::{
    accent_style, err_color, ok_color, text_muted_color, text_muted_style, tool_color,
};
use crate::tui_app::worker_display::{worker_anchor_lines, worker_attention_rank};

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
            let mut end = index + 1;
            while end < state.transcript.len() && fold_kind(&state.transcript[end]) == Some(kind) {
                end += 1;
            }
            let count = end - index;
            if count >= 2 {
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
    let mut entries: Vec<(usize, String)> = state.transcript[start..end]
        .iter()
        .enumerate()
        .filter_map(|(offset, item)| match item {
            TranscriptItem::WorkerAnchor(session_id) => Some((start + offset, session_id.clone())),
            _ => None,
        })
        .collect();
    entries.sort_by_key(|(_, session_id)| {
        state
            .workers
            .values()
            .find(|worker| worker.session_id == *session_id)
            .map(|worker| worker_attention_rank(state, worker))
            .unwrap_or(9)
    });
    let shown = entries.len().min(4);
    for (_, session_id) in entries.iter().take(shown) {
        lines.extend(worker_anchor_lines(state, session_id, wrap_width));
    }
    if entries.len() > shown {
        let more = format!("… {} more workers", entries.len() - shown);
        lines.push(RenderedLine::plain(
            Line::from(Span::styled(format!("    {more}"), text_muted_style())),
            more,
            4,
            None,
        ));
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
        "[- collapse]"
    } else {
        "[+ expand]"
    };
    let (glyph, glyph_color, summary) = match kind {
        FoldKind::Thought => (
            "◌",
            text_muted_color(),
            format!("{count} folded thought blocks"),
        ),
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
            let mut parts = vec![format!("{count} read/search tools")];
            if done > 0 {
                parts.push(format!("{done} done"));
            }
            if running > 0 {
                parts.push(format!("{running} running"));
            }
            if waiting > 0 {
                parts.push(format!("{waiting} waiting"));
            }
            if failed > 0 {
                parts.push(format!("{failed} failed"));
            }
            if cancelled > 0 {
                parts.push(format!("{cancelled} cancelled"));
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
