use super::transcript_blocks::waiting_prompt_lines;
pub(crate) use super::transcript_blocks::{end_compact_rows, faint_style, plan_text, wrap_block};
use super::transcript_live::append_streaming;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Span;
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use crate::tui_app::line_focus::mark_focused;
use crate::tui_app::render_welcome::render_welcome;
use crate::tui_app::render_workers::render_workers;
use crate::tui_app::research_runs::ResearchRun;
use crate::tui_app::selection::{RenderedLine, apply_transcript_highlight};
use crate::tui_app::state::{RenderMetrics, SettledRows, TranscriptCache, TuiState};
use crate::tui_app::theme::{active_theme, text_faint_color};
use crate::tui_app::transcript_folds::append_transcript_items;
use crate::tui_app::ui_chrome::{
    DividerId, DividerMetrics, HitMap, HitTarget, ScrollZone, preserve_inner_spaces,
    render_divider, render_scrollbar,
};
use crate::tui_app::worker_tree::WorkerNode;

pub(crate) fn render_body(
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
        let rows = u16::try_from(state.streaming.workers.len() + state.streaming.boards.len())
            .unwrap_or(u16::MAX);
        let strip_h = rows
            .clamp(1, 3)
            .saturating_add(2)
            .min((area.height / 3).max(2));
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
    let content_area = Rect {
        width: area.width.saturating_sub(1),
        ..area
    };
    metrics.transcript_area = content_area;
    if transcript_is_empty(state) {
        render_welcome(frame, content_area, state, &mut metrics.hit_map);
        return;
    }

    let wrap_width = content_area.width.max(12) as usize;
    let cache = &mut metrics.transcript_cache;
    update_transcript_cache(state, wrap_width, cache);
    let total_lines = cache.lines.len();
    let viewport_h = content_area.height as usize;
    let max_scroll = total_lines.saturating_sub(viewport_h);
    let start_line = if state.viewport.follow_tail {
        max_scroll
    } else {
        state.viewport.scroll_top.min(max_scroll)
    };
    let end_line = (start_line + viewport_h).min(total_lines);
    let visible = cache.lines.get(start_line..end_line).unwrap_or_default();

    for (offset, line) in visible.iter().enumerate() {
        let row_area = Rect::new(
            content_area.x,
            content_area.y + offset as u16,
            content_area.width,
            1,
        );
        push_line_targets(&mut metrics.hit_map, line, row_area);
    }
    let highlighted =
        apply_transcript_highlight(visible, start_line, state.viewport.drag_selection.as_ref());
    let focused = state.streaming.focused_transcript_item.as_ref();
    let highlighted = mark_focused(highlighted, visible, focused);
    frame.render_widget(Paragraph::new(highlighted), content_area);
    preserve_inner_spaces(frame, content_area);

    if !suppress_scrollbar
        && let Some(sb) = render_scrollbar(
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

fn transcript_is_empty(state: &TuiState) -> bool {
    let streaming = &state.streaming;
    state.session.texts_waiting_for_a_turn().next().is_none()
        && streaming.transcript.is_empty()
        && streaming.streaming_assistant.is_empty()
        && streaming.streaming_thought.is_empty()
}

pub(crate) fn push_line_targets(hit_map: &mut HitMap, line: &RenderedLine, row_area: Rect) {
    if let Some(fold_key) = line.fold_key {
        hit_map.push_target(row_area, HitTarget::TranscriptFold(fold_key));
    }
    if line.is_streaming_thought {
        hit_map.push_target(row_area, HitTarget::StreamingThought);
    }
    if let Some(key) = &line.tool_card_key {
        hit_map.push_target(row_area, HitTarget::ToolCard(key.clone()));
    }
    if let Some(session_id) = &line.worker_session {
        hit_map.push_target(row_area, HitTarget::WorkerInspector(session_id.clone()));
    }
    if let Some(name) = &line.board {
        hit_map.push_target(row_area, HitTarget::Board(name.clone()));
    }
    if let Some(turn_id) = line.research {
        hit_map.push_target(row_area, HitTarget::Research(turn_id));
    }
    if let Some(block_idx) = line.copy_block
        && let Some((copy_span, leading_spans)) = line.line.spans.split_last()
    {
        let copy_w = copy_span.content.as_ref().width() as u16;
        let copy_x = row_area.x
            + leading_spans
                .iter()
                .map(|span| span.content.as_ref().width() as u16)
                .sum::<u16>();
        if copy_x.saturating_add(copy_w) <= row_area.x.saturating_add(row_area.width) {
            hit_map.push_target(
                Rect::new(copy_x, row_area.y, copy_w, 1),
                HitTarget::CopyCodeBlock(block_idx),
            );
        }
    }
}

pub(crate) fn measure_transcript_lines(
    state: &TuiState,
    wrap_width: usize,
) -> (Vec<RenderedLine>, Vec<String>) {
    let (item_lines, item_blocks): (Vec<_>, Vec<_>) = state
        .streaming
        .transcript
        .iter()
        .map(|item| wrap_block(item, wrap_width, state))
        .unzip();
    let mut cache = TranscriptCache {
        item_lines,
        item_blocks,
        ..TranscriptCache::default()
    };
    compose_cached_items(state, wrap_width, &mut cache);
    (cache.lines, cache.code_blocks)
}

fn update_transcript_cache(state: &TuiState, wrap_width: usize, cache: &mut TranscriptCache) {
    let current_theme = active_theme();
    if cache.theme_id != Some(current_theme) {
        cache.items.clear();
        cache.item_lines.clear();
        cache.item_blocks.clear();
        cache.theme_id = Some(current_theme);
        refresh_transcript_cache(state, wrap_width, cache);
    } else if cache.version != state.streaming.transcript_version
        || cache.wrap_width != wrap_width
        || cache.full_detail != state.streaming.full_detail
        || cache.shows_actors != state.delegates_work()
    {
        refresh_transcript_cache(state, wrap_width, cache);
    } else if cache.running_times != running_times(state) {
        compose_cached_items(state, wrap_width, cache);
    } else if cache.streamed_version != state.streaming.streamed_version {
        compose_streamed_rows(state, wrap_width, cache);
    }
}

fn running_times(state: &TuiState) -> Vec<String> {
    let workers = state
        .streaming
        .workers
        .values()
        .filter(|worker| !worker.status.terminal())
        .map(WorkerNode::elapsed_label);
    let research = state
        .streaming
        .research_runs
        .values()
        .filter(|run| run.end.is_none())
        .filter_map(ResearchRun::time_label);
    workers.chain(research).collect()
}

fn shared_edge_lengths<T: PartialEq>(left: &[T], right: &[T]) -> (usize, usize) {
    let prefix = left.iter().zip(right).take_while(|(l, r)| l == r).count();
    let suffix = left
        .iter()
        .skip(prefix)
        .rev()
        .zip(right.iter().skip(prefix).rev())
        .take_while(|(l, r)| l == r)
        .count();
    (prefix, suffix)
}

fn refresh_transcript_cache(state: &TuiState, wrap_width: usize, cache: &mut TranscriptCache) {
    let transcript = &state.streaming.transcript;
    let reusable = cache.wrap_width == wrap_width
        && cache.full_detail == state.streaming.full_detail
        && cache.shows_actors == state.delegates_work()
        && cache.expanded_tool_cards == state.streaming.expanded_tool_cards;
    let (prefix, suffix) = if reusable {
        shared_edge_lengths(transcript, &cache.items)
    } else {
        (0, 0)
    };
    let changed = transcript
        .get(prefix..transcript.len() - suffix)
        .unwrap_or_default();
    let (lines, blocks): (Vec<_>, Vec<_>) = changed
        .iter()
        .map(|item| wrap_block(item, wrap_width, state))
        .unzip();
    let replaced = prefix..cache.items.len() - suffix;
    cache
        .items
        .splice(replaced.clone(), changed.iter().cloned());
    cache.item_lines.splice(replaced.clone(), lines);
    cache.item_blocks.splice(replaced, blocks);
    cache.version = state.streaming.transcript_version;
    cache.wrap_width = wrap_width;
    cache.full_detail = state.streaming.full_detail;
    cache.shows_actors = state.delegates_work();
    cache
        .expanded_tool_cards
        .clone_from(&state.streaming.expanded_tool_cards);
    compose_cached_items(state, wrap_width, cache);
}

fn compose_cached_items(state: &TuiState, wrap_width: usize, cache: &mut TranscriptCache) {
    cache.running_times = running_times(state);
    cache.lines.clear();
    cache.code_blocks.clear();
    append_transcript_items(
        &mut cache.lines,
        &mut cache.code_blocks,
        state,
        &cache.item_lines,
        &cache.item_blocks,
        wrap_width,
    );
    cache.settled = SettledRows {
        lines: cache.lines.len(),
        code_blocks: cache.code_blocks.len(),
        streamed_len: 0,
    };
    compose_streamed_rows(state, wrap_width, cache);
}

fn compose_streamed_rows(state: &TuiState, wrap_width: usize, cache: &mut TranscriptCache) {
    cache.streamed_version = state.streaming.streamed_version;
    cache.lines.truncate(cache.settled.lines);
    cache.code_blocks.truncate(cache.settled.code_blocks);
    append_streaming(state, wrap_width, cache);
    let mut waiting = state.session.texts_waiting_for_a_turn().peekable();
    if waiting.peek().is_some() {
        end_compact_rows(&mut cache.lines);
    }
    cache
        .lines
        .extend(waiting.flat_map(|text| waiting_prompt_lines(text, wrap_width)));
}
