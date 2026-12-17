use std::time::{SystemTime, UNIX_EPOCH};

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use crate::tui_app::markdown::{render_markdown_wrapped, wrap_source_plain};
use crate::tui_app::render_workers::render_workers;
use crate::tui_app::selection::{RenderedLine, apply_transcript_highlight};
use crate::tui_app::state::{RenderMetrics, TranscriptItem, TuiState};
use crate::tui_app::theme::{
    SPINNER, accent_style, err_color, ok_color, surface_bg, text_faint_color, text_muted_style,
    text_strong_style, tool_color, user_color, warn_color,
};
use crate::tui_app::transcript_folds::append_transcript_items;
use crate::tui_app::ui_chrome::{
    DividerId, DividerMetrics, HitMap, HitTarget, ScrollZone, preserve_inner_spaces,
    render_divider, render_scrollbar_always,
};

pub fn render_body(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    metrics: &mut RenderMetrics,
) {
    if state.show_workers_pane && area.width >= 96 {
        let pct = state.workers_split_pct.clamp(35, 82);
        let desired_right = (area.width as u32 * (100 - pct) as u32 / 100) as u16;
        let max_right = (area.width / 2).min(42);
        let right_w = desired_right.clamp(28.min(max_right), max_right.max(1));
        let left_w = area.width.saturating_sub(right_w + 1);
        let div_x = area.x + left_w;
        let left_area = Rect::new(area.x, area.y, left_w, area.height);
        let div_area = Rect::new(div_x, area.y, 1, area.height);
        let right_area = Rect::new(div_x + 1, area.y, right_w, area.height);

        render_transcript(frame, left_area, state, metrics, true);
        let active_div = state.active_divider_drag == Some(DividerId::MainWorkers);
        render_divider(frame, div_area, active_div);
        metrics.hit_map.push_divider(DividerMetrics {
            id: DividerId::MainWorkers,
            rect: div_area,
            container: area,
        });
        render_workers(frame, right_area, state, &mut metrics.hit_map);
    } else if state.show_workers_pane {
        let strip_h = (area.height / 4).clamp(3, 5).min(area.height.max(1));
        let transcript_h = area.height.saturating_sub(strip_h);
        let transcript_area = Rect::new(area.x, area.y, area.width, transcript_h);
        let rule_area = Rect::new(area.x, area.y + transcript_h, area.width, 1);
        let workers_area = Rect::new(
            area.x,
            area.y + transcript_h + 1,
            area.width,
            strip_h.saturating_sub(1),
        );
        render_transcript(frame, transcript_area, state, metrics, false);
        frame.render_widget(
            Paragraph::new(Span::styled(
                "─".repeat(area.width as usize),
                Style::default().fg(text_faint_color()),
            )),
            rule_area,
        );
        render_workers(frame, workers_area, state, &mut metrics.hit_map);
    } else {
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
    if state.transcript.is_empty()
        && state.streaming_assistant.is_empty()
        && state.streaming_thought.is_empty()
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
    let live_worker_tick = if state.workers.values().any(|worker| {
        matches!(
            worker.status,
            crate::tui_app::worker_tree::WorkerStatus::Running
        )
    }) {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0)
    } else {
        0
    };
    let cache = &mut metrics.transcript_cache;
    if cache.version != state.transcript_version
        || cache.wrap_width != wrap_width
        || cache.live_worker_tick != live_worker_tick
    {
        refresh_transcript_cache(state, wrap_width, cache);
        cache.live_worker_tick = live_worker_tick;
    }
    let total_lines = cache.lines.len();
    let viewport_h = content_area.height as usize;
    let max_scroll = total_lines.saturating_sub(viewport_h);
    let start_line = max_scroll.saturating_sub(state.scroll_from_bottom);
    let end_line = (start_line + viewport_h).min(total_lines);

    for (offset, line) in cache.lines[start_line..end_line].iter().enumerate() {
        if let Some(fold_key) = line.fold_key {
            let row_y = content_area.y + offset as u16;
            metrics.hit_map.push_target(
                Rect::new(content_area.x, row_y, content_area.width, 1),
                HitTarget::TranscriptFold(fold_key),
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
        state.drag_selection.as_ref(),
    );
    let visible_lines = highlighted
        .into_iter()
        .enumerate()
        .map(|(offset, line)| {
            if cache.lines[start_line + offset].animated {
                animate_spinner_line(line, state.tick)
            } else {
                line
            }
        })
        .collect::<Vec<_>>();
    frame.render_widget(Paragraph::new(visible_lines), content_area);
    preserve_inner_spaces(frame, content_area);

    if !suppress_scrollbar
        && let Some(sb) = render_scrollbar_always(
            frame,
            area,
            total_lines,
            viewport_h,
            start_line,
            state.active_scrollbar_drag == Some(ScrollZone::Transcript),
        )
    {
        metrics.hit_map.push_scrollbar(ScrollZone::Transcript, sb);
    }

    metrics.start_line = start_line;
    metrics.total_lines = total_lines;
}

fn animate_spinner_line(mut line: Line<'static>, tick: u64) -> Line<'static> {
    let spinner = SPINNER[(tick as usize) % SPINNER.len()];
    if let Some(span) = line.spans.first_mut()
        && span.content.starts_with("  ")
    {
        span.content = span.content.replacen(SPINNER[0], spinner, 1).into();
    }
    line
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
    let mut item_lines = Vec::with_capacity(state.transcript.len());
    let mut item_blocks = Vec::with_capacity(state.transcript.len());
    let new_len = state.transcript.len();
    let old_len = cache.items.len();
    let mut prefix = 0usize;
    while prefix < new_len.min(old_len) && state.transcript[prefix] == cache.items[prefix] {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while suffix < (new_len - prefix).min(old_len - prefix)
        && state.transcript[new_len - 1 - suffix] == cache.items[old_len - 1 - suffix]
    {
        suffix += 1;
    }
    for (index, item) in state.transcript.iter().enumerate() {
        let old_index = if cache.wrap_width == wrap_width && index < prefix {
            Some(index)
        } else if cache.wrap_width == wrap_width && index >= new_len.saturating_sub(suffix) {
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
            let (lines, blocks) = wrap_block(item, wrap_width);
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
    cache.version = state.transcript_version;
    cache.wrap_width = wrap_width;
    cache.items = state.transcript.clone();
    cache.item_lines = item_lines;
    cache.item_blocks = item_blocks;
    cache.lines = lines;
    cache.code_blocks = code_blocks;
}

fn build_transcript_lines(state: &TuiState, wrap_width: usize) -> (Vec<RenderedLine>, Vec<String>) {
    let mut lines: Vec<RenderedLine> = Vec::new();
    let mut code_blocks: Vec<String> = Vec::new();
    let mut item_lines = Vec::with_capacity(state.transcript.len());
    let mut item_blocks = Vec::with_capacity(state.transcript.len());
    for item in &state.transcript {
        let (block_lines, blocks) = wrap_block(item, wrap_width);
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

pub fn wrap_block(item: &TranscriptItem, wrap_width: usize) -> (Vec<RenderedLine>, Vec<String>) {
    let mut lines: Vec<RenderedLine> = Vec::new();
    let mut code_blocks: Vec<String> = Vec::new();
    match item {
        TranscriptItem::User(text) => {
            for (line_idx, raw) in text.lines().enumerate() {
                let chunks = wrap_source_plain(raw, wrap_width.saturating_sub(2).max(8));
                for (chunk_idx, chunk) in chunks.into_iter().enumerate() {
                    let prefix = if line_idx == 0 && chunk_idx == 0 {
                        "› "
                    } else {
                        "  "
                    };
                    let line = Line::from(vec![
                        Span::styled(prefix, accent_style().add_modifier(Modifier::BOLD)),
                        Span::styled(
                            chunk.clone(),
                            Style::default()
                                .fg(user_color())
                                .add_modifier(Modifier::BOLD),
                        ),
                    ]);
                    lines.push(RenderedLine::plain(
                        line,
                        chunk,
                        2,
                        (chunk_idx > 0).then_some(""),
                    ));
                }
            }
            lines.push(RenderedLine::empty());
        }
        TranscriptItem::Thought { text, actor } => {
            let label = match actor.as_deref() {
                Some(actor) if !actor.is_empty() => format!("  thinking · {actor}"),
                _ => "  thinking".to_owned(),
            };
            lines.push(RenderedLine::plain(
                Line::from(Span::styled(
                    label,
                    Style::default()
                        .fg(text_faint_color())
                        .add_modifier(Modifier::ITALIC),
                )),
                String::new(),
                2,
                None,
            ));
            for raw in text.lines() {
                let chunks = wrap_source_plain(raw, wrap_width.saturating_sub(4).max(8));
                for (idx, chunk) in chunks.into_iter().enumerate() {
                    lines.push(RenderedLine::plain(
                        Line::from(vec![
                            Span::styled("  │ ", Style::default().fg(text_faint_color())),
                            Span::styled(
                                chunk.clone(),
                                text_muted_style().add_modifier(Modifier::ITALIC),
                            ),
                        ]),
                        chunk,
                        4,
                        (idx > 0).then_some(""),
                    ));
                }
            }
            lines.push(RenderedLine::empty());
        }
        TranscriptItem::Assistant { text, actor } => {
            if let Some(actor) = actor.as_deref().filter(|a| !a.is_empty()) {
                lines.push(RenderedLine::plain(
                    Line::from(Span::styled(
                        format!("  {actor}"),
                        Style::default().fg(text_faint_color()),
                    )),
                    String::new(),
                    2,
                    None,
                ));
            }
            let mut md = render_markdown_wrapped(text, wrap_width);
            code_blocks.append(&mut md.code_blocks);
            lines.extend(md.lines);
            lines.push(RenderedLine::empty());
        }
        TranscriptItem::Tool {
            title,
            status,
            actor,
            ..
        } => {
            let (glyph, color) = match status.as_str() {
                "completed" | "done" | "ok" => ("✓", ok_color()),
                "failed" | "error" => ("×", err_color()),
                "cancelled" => ("⊘", warn_color()),
                "waiting" | "pending" | "queued" => {
                    ("◌", crate::tui_app::theme::text_muted_color())
                }
                _ => ("●", tool_color()),
            };
            let src = format!("{title} [{status}]");
            let mut spans = vec![
                Span::styled(format!("  {glyph} "), Style::default().fg(color)),
                Span::styled(title.clone(), text_muted_style()),
                Span::styled(
                    format!("  [{status}]"),
                    Style::default().fg(text_faint_color()),
                ),
            ];
            if let Some(actor) = actor.as_deref().filter(|a| !a.is_empty()) {
                spans.push(Span::styled(
                    format!(" · {actor}"),
                    Style::default().fg(text_faint_color()),
                ));
            }
            let rendered = RenderedLine::plain(Line::from(spans), src, 4, None);
            lines.push(rendered);
        }
        TranscriptItem::WorkerAnchor(_) => {}
        TranscriptItem::System(text) => {
            lines.push(RenderedLine::plain(
                Line::from(vec![
                    Span::styled("  · ", Style::default().fg(text_faint_color())),
                    Span::styled(text.clone(), text_muted_style()),
                ]),
                text.clone(),
                4,
                None,
            ));
            lines.push(RenderedLine::empty());
        }
    }
    (lines, code_blocks)
}

fn append_streaming(
    state: &TuiState,
    wrap_width: usize,
    lines: &mut Vec<RenderedLine>,
    code_blocks: &mut Vec<String>,
) {
    let stream_actor = state
        .streaming_actor
        .clone()
        .or_else(|| crate::tui_app::worker_display::active_actor_label(state));
    if !state.streaming_thought.is_empty() {
        let label = match stream_actor.as_deref() {
            Some(actor) if !actor.is_empty() => format!("  thinking… · {actor}"),
            _ => "  thinking…".to_owned(),
        };
        lines.push(RenderedLine::plain(
            Line::from(Span::styled(
                label,
                Style::default()
                    .fg(text_faint_color())
                    .add_modifier(Modifier::ITALIC),
            )),
            String::new(),
            2,
            None,
        ));
        for raw in state.streaming_thought.lines() {
            let chunks = wrap_source_plain(raw, wrap_width.saturating_sub(4).max(8));
            for (idx, chunk) in chunks.into_iter().enumerate() {
                lines.push(RenderedLine::plain(
                    Line::from(vec![
                        Span::styled("  │ ", Style::default().fg(text_faint_color())),
                        Span::styled(
                            chunk.clone(),
                            text_muted_style().add_modifier(Modifier::ITALIC),
                        ),
                    ]),
                    chunk,
                    4,
                    (idx > 0).then_some(""),
                ));
            }
        }
    }
    if !state.streaming_assistant.is_empty() {
        if let Some(actor) = stream_actor.as_deref().filter(|a| !a.is_empty()) {
            lines.push(RenderedLine::plain(
                Line::from(Span::styled(
                    format!("  {actor}"),
                    Style::default().fg(text_faint_color()),
                )),
                String::new(),
                2,
                None,
            ));
        }
        let offset = code_blocks.len();
        let mut md = render_markdown_wrapped(&state.streaming_assistant, wrap_width);
        for rendered in &mut md.lines {
            if let Some(block_idx) = rendered.copy_block.as_mut() {
                *block_idx += offset;
            }
        }
        code_blocks.extend(md.code_blocks);
        lines.extend(md.lines);
    } else if state.active_turn.is_some() {
        let spinner = SPINNER[0];
        let elapsed = state
            .turn_started_at
            .map(|start| format!(" ({}s)", start.elapsed().as_secs()))
            .unwrap_or_default();
        let mut spans = vec![
            Span::styled(format!("  {spinner} "), accent_style()),
            Span::styled(format!("Working{elapsed}..."), text_muted_style()),
        ];
        if let Some(actor) = stream_actor.as_deref().filter(|a| !a.is_empty()) {
            spans.push(Span::styled(
                format!(" · {actor}"),
                Style::default().fg(text_faint_color()),
            ));
        }
        lines.push(RenderedLine::plain(Line::from(spans), String::new(), 4, None).animated());
    }
}

fn render_welcome(frame: &mut Frame<'_>, area: Rect, state: &TuiState, hit_map: &mut HitMap) {
    let model = state.controls.current_model.as_deref().unwrap_or("default");
    let harness_label = if state.harness.is_empty() {
        "none".to_owned()
    } else {
        format!("{} ({model})", state.harness)
    };
    let cwd = state.local_cwd.display().to_string();
    let quick_items = ["/setup", "/model", "/tiers", "/resume", "/help"];
    let mut quick_spans = vec![Span::raw("  ")];
    let mut chip_cols = Vec::new();
    let mut col = 2usize;
    for (idx, cmd) in quick_items.iter().enumerate() {
        if idx > 0 {
            quick_spans.push(Span::raw("  "));
            col += 2;
        }
        let chip = format!(" {cmd} ");
        let cw = chip.width();
        if col + cw <= area.width as usize {
            chip_cols.push((col, cw, *cmd));
            quick_spans.push(Span::styled(
                chip,
                accent_style().bg(surface_bg()).add_modifier(Modifier::BOLD),
            ));
            col += cw;
        }
    }

    let lines = vec![
        Line::raw(""),
        Line::from(vec![
            Span::raw("  "),
            Span::styled("acpc", accent_style().add_modifier(Modifier::BOLD)),
        ]),
        Line::raw(""),
        Line::from(vec![
            Span::styled("  Harness   ", Style::default().fg(text_faint_color())),
            Span::styled(harness_label, text_strong_style()),
        ]),
        Line::from(vec![
            Span::styled("  Tiers     ", Style::default().fg(text_faint_color())),
            Span::styled(state.tier_summary(), Style::default().fg(tool_color())),
        ]),
        Line::from(vec![
            Span::styled("  Workspace ", Style::default().fg(text_faint_color())),
            Span::styled(cwd, text_muted_style()),
        ]),
        Line::from(vec![
            Span::styled("  State     ", Style::default().fg(text_faint_color())),
            Span::styled(
                if state.session_connected {
                    "connected"
                } else {
                    "disconnected — launches on first send"
                },
                Style::default().fg(if state.session_connected {
                    ok_color()
                } else {
                    warn_color()
                }),
            ),
        ]),
        Line::raw(""),
        Line::from(quick_spans),
    ];
    for (row, line) in lines.into_iter().enumerate() {
        if row >= area.height as usize {
            break;
        }
        let row_area = Rect::new(area.x, area.y + row as u16, area.width, 1);
        if row == 8 {
            for (chip_col, chip_w, cmd) in &chip_cols {
                hit_map.push_target(
                    Rect::new(area.x + *chip_col as u16, row_area.y, *chip_w as u16, 1),
                    HitTarget::WelcomeAction(cmd),
                );
            }
        }
        frame.render_widget(Paragraph::new(line), row_area);
    }
}
