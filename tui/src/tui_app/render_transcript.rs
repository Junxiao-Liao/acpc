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
    let (rendered_lines, code_blocks) = build_transcript_lines(state, wrap_width);
    let total_lines = rendered_lines.len();
    let viewport_h = content_area.height as usize;
    let max_scroll = total_lines.saturating_sub(viewport_h);
    let start_line = max_scroll.saturating_sub(state.scroll_from_bottom);
    let end_line = (start_line + viewport_h).min(total_lines);

    for (offset, line) in rendered_lines[start_line..end_line].iter().enumerate() {
        if let Some(block_idx) = line.copy_block {
            let row_y = content_area.y + offset as u16;
            metrics.hit_map.push_target(
                Rect::new(content_area.x, row_y, content_area.width.min(32), 1),
                HitTarget::CopyCodeBlock(block_idx),
            );
        }
    }

    let visible_lines = apply_transcript_highlight(
        &rendered_lines[start_line..end_line],
        start_line,
        state.drag_selection.as_ref(),
    );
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
    metrics.line_index = rendered_lines;
    metrics.code_blocks = code_blocks;
}

fn build_transcript_lines(state: &TuiState, wrap_width: usize) -> (Vec<RenderedLine>, Vec<String>) {
    let mut lines: Vec<RenderedLine> = Vec::new();
    let mut code_blocks: Vec<String> = Vec::new();

    for item in &state.transcript {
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
                let offset = code_blocks.len();
                let mut md = render_markdown_wrapped(text, wrap_width);
                for rendered in &mut md.lines {
                    if let Some(block_idx) = rendered.copy_block.as_mut() {
                        *block_idx += offset;
                    }
                }
                code_blocks.extend(md.code_blocks);
                lines.extend(md.lines);
                lines.push(RenderedLine::empty());
            }
            TranscriptItem::Tool { title, status, .. } => {
                let (glyph, color) = match status.as_str() {
                    "completed" | "done" | "ok" => ("✓", OK_COLOR),
                    "failed" | "error" => ("✗", ERR_COLOR),
                    "cancelled" => ("○", WARN_COLOR),
                    _ => (SPINNER[(state.tick as usize) % SPINNER.len()], TOOL_COLOR),
                };
                let src = format!("{title} [{status}]");
                lines.push(RenderedLine::plain(
                    Line::from(vec![
                        Span::styled(format!("  {glyph} "), Style::default().fg(color)),
                        Span::styled(title.clone(), Style::default().fg(TEXT_MUTED)),
                        Span::styled(format!("  [{status}]"), Style::default().fg(TEXT_FAINT)),
                    ]),
                    src,
                    4,
                    None,
                ));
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
    }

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
        let spinner = SPINNER[(state.tick as usize) % SPINNER.len()];
        let elapsed = state
            .turn_started_at
            .map(|start| format!(" ({}s)", start.elapsed().as_secs()))
            .unwrap_or_default();
        lines.push(RenderedLine::plain(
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
        ));
    }

    (lines, code_blocks)
}

fn render_welcome(frame: &mut Frame<'_>, area: Rect, state: &TuiState, hit_map: &mut HitMap) {
    let model = state.controls.current_model.as_deref().unwrap_or("default");
    let harness_label = if state.harness.is_empty() {
        "none configured".to_owned()
    } else {
        format!("{} ({model})", state.harness)
    };
    let cwd = state.local_cwd.display().to_string();
    let quick_y = area.y + 7;
    let quick_items = [
        ("/setup", "setup"),
        ("/model", "models"),
        ("/fusion", "tiers"),
        ("/resume", "sessions"),
        ("/help", "help"),
    ];
    let mut quick_spans = vec![Span::styled(
        "  Quick actions  ",
        Style::default().fg(TEXT_FAINT),
    )];
    let mut col = area.x + 17;
    for (idx, (cmd, label)) in quick_items.iter().enumerate() {
        if idx > 0 {
            quick_spans.push(Span::styled("  ", Style::default()));
            col += 2;
        }
        let chip = format!(" {cmd} ({label}) ");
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
            Span::styled("  local ACP meta-harness", Style::default().fg(TEXT_MUTED)),
        ]),
        Line::raw(""),
        Line::from(vec![
            Span::styled("  Harness   ", Style::default().fg(TEXT_FAINT)),
            Span::styled(harness_label, Style::default().fg(TEXT_STRONG)),
        ]),
        Line::from(vec![
            Span::styled("  Fusion    ", Style::default().fg(TEXT_FAINT)),
            Span::styled(state.tier_summary(), Style::default().fg(TOOL_COLOR)),
        ]),
        Line::from(vec![
            Span::styled("  Workspace ", Style::default().fg(TEXT_FAINT)),
            Span::styled(cwd, Style::default().fg(TEXT_MUTED)),
        ]),
        Line::raw(""),
        Line::from(quick_spans),
        Line::raw(""),
        Line::from(Span::styled(
            "  Tip: drag in transcript to copy clean markdown · drag scrollbars/dividers · Ctrl+S native Copy Mode",
            Style::default().fg(TEXT_FAINT),
        )),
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
            " Workers (drag ◄│► to resize)",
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
