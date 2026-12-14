use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
use unicode_width::UnicodeWidthStr;

use crate::tui_app::markdown::{render_markdown_wrapped, wrap_source_plain};
use crate::tui_app::selection::{RenderedLine, apply_transcript_highlight};
use crate::tui_app::state::{RenderMetrics, TranscriptItem, TuiState};
use crate::tui_app::theme::{
    ACCENT, ERR_COLOR, OK_COLOR, SPINNER, SURFACE_RAISED, TEXT_FAINT, TEXT_MUTED, TEXT_STRONG,
    TOOL_COLOR, USER_COLOR, WARN_COLOR,
};
use crate::tui_app::ui_chrome::{
    DividerId, DividerMetrics, HitMap, HitTarget, ScrollZone, render_divider, render_scrollbar,
};

pub fn render_body(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    metrics: &mut RenderMetrics,
) {
    if state.show_workers_pane && area.width >= 82 {
        let pct = state.workers_split_pct.clamp(35, 82);
        let left_w = ((area.width as u32 * pct as u32) / 100).max(36) as u16;
        let div_x = area.x + left_w;
        let right_w = area.width.saturating_sub(left_w + 1);
        let left_area = Rect::new(area.x, area.y, left_w, area.height);
        let div_area = Rect::new(div_x, area.y, 1, area.height);
        let right_area = Rect::new(div_x + 1, area.y, right_w, area.height);

        render_transcript(frame, left_area, state, metrics);
        let active_div = state.active_divider_drag == Some(DividerId::MainWorkers);
        render_divider(frame, div_area, active_div);
        metrics.hit_map.push_divider(DividerMetrics {
            id: DividerId::MainWorkers,
            rect: div_area,
            container: area,
        });
        render_workers(frame, right_area, state, &mut metrics.hit_map);
    } else {
        render_transcript(frame, area, state, metrics);
    }
}

fn render_transcript(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    metrics: &mut RenderMetrics,
) {
    metrics
        .hit_map
        .push_scroll_zone(area, ScrollZone::Transcript);
    if state.transcript.is_empty()
        && state.streaming_assistant.is_empty()
        && state.streaming_thought.is_empty()
    {
        metrics.transcript_area = area;
        render_welcome(frame, area, state, &mut metrics.hit_map);
        return;
    }

    let content_area = Rect {
        width: area.width.saturating_sub(1),
        ..area
    };
    metrics.transcript_area = content_area;
    let wrap_width = content_area.width.max(12) as usize;
    let cache = &mut metrics.transcript_cache;
    if cache.version != state.transcript_version || cache.wrap_width != wrap_width {
        refresh_transcript_cache(state, wrap_width, cache);
    }
    let total_lines = cache.lines.len();
    let viewport_h = content_area.height as usize;
    let max_scroll = total_lines.saturating_sub(viewport_h);
    let start_line = max_scroll.saturating_sub(state.scroll_from_bottom);
    let end_line = (start_line + viewport_h).min(total_lines);

    for (offset, line) in cache.lines[start_line..end_line].iter().enumerate() {
        if let Some(block_idx) = line.copy_block {
            let row_y = content_area.y + offset as u16;
            metrics.hit_map.push_target(
                Rect::new(content_area.x, row_y, content_area.width.min(32), 1),
                HitTarget::CopyCodeBlock(block_idx),
            );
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

    if let Some(sb) = render_scrollbar(
        frame,
        area,
        total_lines,
        viewport_h,
        start_line,
        state.active_scrollbar_drag == Some(ScrollZone::Transcript),
    ) {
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
    for (block_lines, blocks) in item_lines.iter().zip(item_blocks.iter()) {
        append_block(
            &mut lines,
            &mut code_blocks,
            block_lines.clone(),
            blocks.clone(),
        );
    }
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
    for item in &state.transcript {
        let (block_lines, blocks) = wrap_block(item, wrap_width);
        append_block(&mut lines, &mut code_blocks, block_lines, blocks);
    }
    append_streaming(state, wrap_width, &mut lines, &mut code_blocks);
    (lines, code_blocks)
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
                        Span::styled(
                            prefix,
                            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(
                            chunk.clone(),
                            Style::default().fg(USER_COLOR).add_modifier(Modifier::BOLD),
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
        TranscriptItem::Thought(text) => {
            lines.push(RenderedLine::plain(
                Line::from(Span::styled(
                    "  thinking",
                    Style::default()
                        .fg(TEXT_FAINT)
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
                            Span::styled("  │ ", Style::default().fg(TEXT_FAINT)),
                            Span::styled(
                                chunk.clone(),
                                Style::default()
                                    .fg(TEXT_MUTED)
                                    .add_modifier(Modifier::ITALIC),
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
        TranscriptItem::Assistant(text) => {
            let mut md = render_markdown_wrapped(text, wrap_width);
            code_blocks.append(&mut md.code_blocks);
            lines.extend(md.lines);
            lines.push(RenderedLine::empty());
        }
        TranscriptItem::Tool { title, status, .. } => {
            let (glyph, color) = match status.as_str() {
                "completed" | "done" | "ok" => ("✓", OK_COLOR),
                "failed" | "error" => ("✗", ERR_COLOR),
                "cancelled" => ("○", WARN_COLOR),
                _ => (SPINNER[0], TOOL_COLOR),
            };
            let src = format!("{title} [{status}]");
            let rendered = RenderedLine::plain(
                Line::from(vec![
                    Span::styled(format!("  {glyph} "), Style::default().fg(color)),
                    Span::styled(title.clone(), Style::default().fg(TEXT_MUTED)),
                    Span::styled(format!("  [{status}]"), Style::default().fg(TEXT_FAINT)),
                ]),
                src,
                4,
                None,
            );
            if matches!(glyph, "⠋") {
                lines.push(rendered.animated());
            } else {
                lines.push(rendered);
            }
        }
        TranscriptItem::System(text) => {
            lines.push(RenderedLine::plain(
                Line::from(vec![
                    Span::styled("  · ", Style::default().fg(TEXT_FAINT)),
                    Span::styled(text.clone(), Style::default().fg(TEXT_MUTED)),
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
    if !state.streaming_thought.is_empty() {
        lines.push(RenderedLine::plain(
            Line::from(Span::styled(
                "  thinking…",
                Style::default()
                    .fg(TEXT_FAINT)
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
                        Span::styled("  │ ", Style::default().fg(TEXT_FAINT)),
                        Span::styled(
                            chunk.clone(),
                            Style::default()
                                .fg(TEXT_MUTED)
                                .add_modifier(Modifier::ITALIC),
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
        lines.push(
            RenderedLine::plain(
                Line::from(vec![
                    Span::styled(format!("  {spinner} "), Style::default().fg(ACCENT)),
                    Span::styled(
                        format!("Working{elapsed}..."),
                        Style::default().fg(TEXT_MUTED),
                    ),
                ]),
                String::new(),
                4,
                None,
            )
            .animated(),
        );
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
    let quick_y = area.y + 7;
    let quick_items = ["/setup", "/model", "/tiers", "/resume", "/help"];
    let mut quick_spans = vec![Span::raw("  ")];
    let mut col = area.x + 2;
    for (idx, cmd) in quick_items.iter().enumerate() {
        if idx > 0 {
            quick_spans.push(Span::raw("  "));
            col += 2;
        }
        let chip = format!(" {cmd} ");
        let cw = chip.width() as u16;
        if col + cw <= area.x + area.width {
            hit_map.push_target(
                Rect::new(col, quick_y, cw, 1),
                HitTarget::WelcomeAction(cmd),
            );
            quick_spans.push(Span::styled(
                chip,
                Style::default()
                    .fg(ACCENT)
                    .bg(SURFACE_RAISED)
                    .add_modifier(Modifier::BOLD),
            ));
            col += cw;
        }
    }

    let lines = vec![
        Line::raw(""),
        Line::from(vec![
            Span::raw("  "),
            Span::styled(
                "acpc",
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::raw(""),
        Line::from(vec![
            Span::styled("  Harness   ", Style::default().fg(TEXT_FAINT)),
            Span::styled(harness_label, Style::default().fg(TEXT_STRONG)),
        ]),
        Line::from(vec![
            Span::styled("  Tiers     ", Style::default().fg(TEXT_FAINT)),
            Span::styled(state.tier_summary(), Style::default().fg(TOOL_COLOR)),
        ]),
        Line::from(vec![
            Span::styled("  Workspace ", Style::default().fg(TEXT_FAINT)),
            Span::styled(cwd, Style::default().fg(TEXT_MUTED)),
        ]),
        Line::from(vec![
            Span::styled("  State     ", Style::default().fg(TEXT_FAINT)),
            Span::styled(
                if state.session_connected {
                    "connected"
                } else {
                    "disconnected — launches on first send"
                },
                Style::default().fg(if state.session_connected {
                    OK_COLOR
                } else {
                    WARN_COLOR
                }),
            ),
        ]),
        Line::raw(""),
        Line::from(quick_spans),
    ];
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), area);
}

fn render_workers(frame: &mut Frame<'_>, area: Rect, state: &TuiState, hit_map: &mut HitMap) {
    hit_map.push_scroll_zone(area, ScrollZone::Workers);
    let mut lines: Vec<Line<'static>> = Vec::new();
    if state.workers.is_empty() {
        lines.push(Line::from(Span::styled(
            " No active workers yet.",
            Style::default().fg(TEXT_FAINT),
        )));
    } else {
        for card in state.workers.values() {
            let color = match card.status.as_str() {
                "idle" | "completed" => OK_COLOR,
                "error" | "failed" => ERR_COLOR,
                _ => TOOL_COLOR,
            };
            lines.push(Line::from(vec![
                Span::styled(
                    format!(" {}", card.title),
                    Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                ),
                Span::styled(format!(" [{}]", card.status), Style::default().fg(color)),
            ]));
            if !card.summary.is_empty() {
                lines.push(Line::from(Span::styled(
                    format!("  {}", card.summary),
                    Style::default().fg(TEXT_MUTED),
                )));
            }
            lines.push(Line::raw(""));
        }
    }
    let header = Rect::new(area.x, area.y, area.width, 1);
    let list_area = Rect::new(
        area.x,
        area.y + 1,
        area.width,
        area.height.saturating_sub(1),
    );
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            " Workers",
            Style::default().fg(TEXT_MUTED).add_modifier(Modifier::BOLD),
        ))),
        header,
    );
    let view_h = list_area.height as usize;
    let total = lines.len();
    let max_scroll = total.saturating_sub(view_h);
    let scroll = state.workers_scroll.min(max_scroll);
    let visible: Vec<Line<'static>> = lines.into_iter().skip(scroll).take(view_h).collect();
    frame.render_widget(
        Paragraph::new(visible).wrap(Wrap { trim: false }),
        Rect::new(
            list_area.x,
            list_area.y,
            list_area.width.saturating_sub(1),
            list_area.height,
        ),
    );
    if let Some(sb) = render_scrollbar(
        frame,
        list_area,
        total,
        view_h,
        scroll,
        state.active_scrollbar_drag == Some(ScrollZone::Workers),
    ) {
        hit_map.push_scrollbar(ScrollZone::Workers, sb);
    }
}
