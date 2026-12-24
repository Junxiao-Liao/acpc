use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::markdown::{render_markdown_wrapped, wrap_source_plain};
use crate::tui_app::render_welcome::render_welcome;
use crate::tui_app::render_workers::render_workers;
use crate::tui_app::selection::{RenderedLine, apply_transcript_highlight};
use crate::tui_app::state::{RenderMetrics, TranscriptItem, TuiState};
use crate::tui_app::theme::{
    accent_style, err_color, ok_color, text_faint_color, text_muted_style, tool_color, user_color,
    warn_color,
};
use crate::tui_app::transcript_folds::{append_transcript_items, line_count_label};
use crate::tui_app::ui_chrome::{
    DividerId, DividerMetrics, HitTarget, ScrollZone, preserve_inner_spaces, render_divider,
    render_scrollbar_always,
};

pub fn render_body(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    metrics: &mut RenderMetrics,
) {
    if state.workers_pane_visible() && area.width >= 96 {
        let pct = state.viewport.workers_split_pct.clamp(35, 82);
        let desired_right = (area.width as u32 * (100 - pct) as u32 / 100) as u16;
        let max_right = (area.width / 2).min(42);
        let right_w = desired_right.clamp(28.min(max_right), max_right.max(1));
        let left_w = area.width.saturating_sub(right_w + 1);
        let div_x = area.x + left_w;
        let left_area = Rect::new(area.x, area.y, left_w, area.height);
        let div_area = Rect::new(div_x, area.y, 1, area.height);
        let right_area = Rect::new(div_x + 1, area.y, right_w, area.height);

        render_transcript(frame, left_area, state, metrics, true);
        let active_div = state.viewport.active_divider_drag == Some(DividerId::MainWorkers);
        render_divider(frame, div_area, active_div);
        metrics.hit_map.push_divider(DividerMetrics {
            id: DividerId::MainWorkers,
            rect: div_area,
            container: area,
        });
        metrics.workers_area = Some(right_area);
        render_workers(frame, right_area, state, &mut metrics.hit_map);
    } else if state.workers_pane_visible() && area.height >= 2 {
        let strip_h = (area.height / 4).clamp(2, 5).min(area.height);
        let transcript_h = area.height.saturating_sub(strip_h);
        let transcript_area = Rect::new(area.x, area.y, area.width, transcript_h);
        let rule_area = Rect::new(area.x, area.y + transcript_h, area.width, 1);
        let workers_area = Rect::new(
            area.x,
            area.y + transcript_h + 1,
            area.width,
            strip_h.saturating_sub(1),
        );
        metrics.workers_area = Some(workers_area);
        render_transcript(frame, transcript_area, state, metrics, false);
        if rule_area.y < area.bottom() {
            frame.render_widget(
                Paragraph::new(Span::styled(
                    "─".repeat(area.width as usize),
                    Style::default().fg(text_faint_color()),
                )),
                rule_area,
            );
        }
        render_workers(frame, workers_area, state, &mut metrics.hit_map);
    } else {
        metrics.workers_area = None;
        render_transcript(frame, area, state, metrics, false);
    }
}

fn render_transcript(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    metrics: &mut RenderMetrics,
    suppress_scrollbar: bool,
) {
    metrics
        .hit_map
        .push_scroll_zone(area, ScrollZone::Transcript);
    let has_worker_streaming = state
        .streaming.worker_streaming
        .values()
        .any(|buffer| !buffer.thought.is_empty() || !buffer.assistant.is_empty());
    if state.streaming.transcript.is_empty()
        && state.streaming.streaming_assistant.is_empty()
        && state.streaming.streaming_thought.is_empty()
        && !has_worker_streaming
    {
        let content_area = Rect {
            width: area.width.saturating_sub(1),
            ..area
        };
        metrics.transcript_area = content_area;
        render_welcome(frame, content_area, state, &mut metrics.hit_map);
        if !suppress_scrollbar
            && let Some(sb) =
                render_scrollbar_always(frame, area, 1, area.height.max(1) as usize, 0, false)
        {
            metrics.hit_map.push_scrollbar(ScrollZone::Transcript, sb);
        }
        return;
    }

    let content_area = Rect {
        width: area.width.saturating_sub(1),
        ..area
    };
    metrics.transcript_area = content_area;
    let wrap_width = content_area.width.max(12) as usize;
    let current_theme = crate::tui_app::theme::active_theme();
    let cache = &mut metrics.transcript_cache;
    if cache.theme_id != Some(current_theme) {
        cache.items.clear();
        cache.item_lines.clear();
        cache.item_blocks.clear();
        cache.theme_id = Some(current_theme);
        refresh_transcript_cache(state, wrap_width, cache);
    } else if cache.version != state.streaming.transcript_version
        || cache.wrap_width != wrap_width
        || cache.full_detail != state.streaming.full_detail
    {
        refresh_transcript_cache(state, wrap_width, cache);
    }
    let total_lines = cache.lines.len();
    let viewport_h = content_area.height as usize;
    let max_scroll = total_lines.saturating_sub(viewport_h);
    let start_line = if state.viewport.follow_tail {
        max_scroll
    } else {
        state.viewport.scroll_top.min(max_scroll)
    };
    let end_line = (start_line + viewport_h).min(total_lines);

    for (offset, line) in cache.lines[start_line..end_line].iter().enumerate() {
        if let Some(fold_key) = line.fold_key {
            let row_y = content_area.y + offset as u16;
            metrics.hit_map.push_target(
                Rect::new(content_area.x, row_y, content_area.width, 1),
                HitTarget::TranscriptFold(fold_key),
            );
        }
        if let Some(key) = &line.streaming_thought_key {
            let row_y = content_area.y + offset as u16;
            metrics.hit_map.push_target(
                Rect::new(content_area.x, row_y, content_area.width, 1),
                HitTarget::StreamingThought(key.clone()),
            );
        }
        if let Some(key) = &line.tool_card_key {
            let row_y = content_area.y + offset as u16;
            metrics.hit_map.push_target(
                Rect::new(content_area.x, row_y, content_area.width, 1),
                HitTarget::ToolCard(key.clone()),
            );
        }
        if let Some(session_id) = &line.worker_session {
            let row_y = content_area.y + offset as u16;
            metrics.hit_map.push_target(
                Rect::new(content_area.x, row_y, content_area.width, 1),
                HitTarget::WorkerInspector(session_id.clone()),
            );
        }
        if let Some(block_idx) = line.copy_block
            && let Some(copy_span) = line.line.spans.last()
        {
            let row_y = content_area.y + offset as u16;
            let copy_w = copy_span.content.as_ref().width() as u16;
            let copy_x = content_area.x
                + line
                    .line
                    .spans
                    .iter()
                    .take(line.line.spans.len().saturating_sub(1))
                    .map(|span| span.content.as_ref().width() as u16)
                    .sum::<u16>();
            if copy_x.saturating_add(copy_w) <= content_area.x.saturating_add(content_area.width) {
                metrics.hit_map.push_target(
                    Rect::new(copy_x, row_y, copy_w, 1),
                    HitTarget::CopyCodeBlock(block_idx),
                );
            }
        }
    }

    let highlighted = apply_transcript_highlight(
        &cache.lines[start_line..end_line],
        start_line,
        state.viewport.drag_selection.as_ref(),
    );
    let visible_lines = highlighted.into_iter().collect::<Vec<_>>();
    frame.render_widget(Paragraph::new(visible_lines), content_area);
    preserve_inner_spaces(frame, content_area);

    if !suppress_scrollbar
        && let Some(sb) = render_scrollbar_always(
            frame,
            area,
            total_lines,
            viewport_h,
            start_line,
            state.viewport.active_scrollbar_drag == Some(ScrollZone::Transcript),
        )
    {
        metrics.hit_map.push_scrollbar(ScrollZone::Transcript, sb);
    }

    metrics.start_line = start_line;
    metrics.total_lines = total_lines;
}

pub fn measure_transcript_lines(
    state: &TuiState,
    wrap_width: usize,
) -> (Vec<RenderedLine>, Vec<String>) {
    build_transcript_lines(state, wrap_width)
}

fn refresh_transcript_cache(
    state: &TuiState,
    wrap_width: usize,
    cache: &mut crate::tui_app::state::TranscriptCache,
) {
    let mut item_lines = Vec::with_capacity(state.streaming.transcript.len());
    let mut item_blocks = Vec::with_capacity(state.streaming.transcript.len());
    let new_len = state.streaming.transcript.len();
    let old_len = cache.items.len();
    let mut prefix = 0usize;
    while prefix < new_len.min(old_len) && state.streaming.transcript[prefix] == cache.items[prefix] {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while suffix < (new_len - prefix).min(old_len - prefix)
        && state.streaming.transcript[new_len - 1 - suffix] == cache.items[old_len - 1 - suffix]
    {
        suffix += 1;
    }
    for (index, item) in state.streaming.transcript.iter().enumerate() {
        let reusable = cache.wrap_width == wrap_width
            && cache.full_detail == state.streaming.full_detail
            && cache.expanded_tool_cards == state.streaming.expanded_tool_cards
            && cache.focused_tool_card == state.streaming.focused_tool_card;
        let old_index = if reusable && index < prefix {
            Some(index)
        } else if reusable && index >= new_len.saturating_sub(suffix) {
            let offset = index - new_len.saturating_sub(suffix);
            Some(old_len - suffix + offset).filter(|old| *old < old_len)
        } else {
            None
        };
        if let Some(old_index) = old_index
            && cache.items.get(old_index) == Some(item)
            && cache.item_lines.get(old_index).is_some()
            && cache.item_blocks.get(old_index).is_some()
        {
            item_lines.push(cache.item_lines[old_index].clone());
            item_blocks.push(cache.item_blocks[old_index].clone());
        } else {
            let (lines, blocks) = wrap_block(item, wrap_width, state);
            item_lines.push(lines);
            item_blocks.push(blocks);
        }
    }
    let mut lines = Vec::new();
    let mut code_blocks = Vec::new();
    append_transcript_items(
        &mut lines,
        &mut code_blocks,
        state,
        &item_lines,
        &item_blocks,
        wrap_width,
    );
    append_streaming(state, wrap_width, &mut lines, &mut code_blocks);
    cache.version = state.streaming.transcript_version;
    cache.wrap_width = wrap_width;
    cache.full_detail = state.streaming.full_detail;
    cache.expanded_tool_cards = state.streaming.expanded_tool_cards.clone();
    cache.focused_tool_card = state.streaming.focused_tool_card.clone();
    cache.items = state.streaming.transcript.clone();
    cache.item_lines = item_lines;
    cache.item_blocks = item_blocks;
    cache.lines = lines;
    cache.code_blocks = code_blocks;
}

fn build_transcript_lines(state: &TuiState, wrap_width: usize) -> (Vec<RenderedLine>, Vec<String>) {
    let mut lines: Vec<RenderedLine> = Vec::new();
    let mut code_blocks: Vec<String> = Vec::new();
    let mut item_lines = Vec::with_capacity(state.streaming.transcript.len());
    let mut item_blocks = Vec::with_capacity(state.streaming.transcript.len());
    for item in &state.streaming.transcript {
        let (block_lines, blocks) = wrap_block(item, wrap_width, state);
        item_lines.push(block_lines);
        item_blocks.push(blocks);
    }
    append_transcript_items(
        &mut lines,
        &mut code_blocks,
        state,
        &item_lines,
        &item_blocks,
        wrap_width,
    );
    append_streaming(state, wrap_width, &mut lines, &mut code_blocks);
    (lines, code_blocks)
}

include!("render_transcript_part1.rs");
include!("render_transcript_part2.rs");
