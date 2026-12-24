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

pub fn wrap_block(
    item: &TranscriptItem,
    wrap_width: usize,
    state: &TuiState,
) -> (Vec<RenderedLine>, Vec<String>) {
    let full_detail = state.streaming.full_detail;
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
            let actor = actor
                .as_deref()
                .filter(|actor| state.session.orchestration.is_some() && !actor.is_empty());
            let label = match actor {
                Some(actor) => t!(app::THINKING_ACTOR, actor = actor).into_owned(),
                None => t!(app::THINKING).into_owned(),
            };
            lines.push(RenderedLine::from_styled_spans(
                4,
                vec![
                    Span::styled("  ▾ ", Style::default().fg(text_faint_color())),
                    Span::styled(
                        label,
                        Style::default()
                            .fg(text_faint_color())
                            .add_modifier(Modifier::ITALIC),
                    ),
                ],
                None,
            ));
            for raw in text.lines() {
                let chunks = wrap_source_plain(raw, wrap_width.saturating_sub(4).max(8));
                for (idx, chunk) in chunks.into_iter().enumerate() {
                    lines.push(RenderedLine::from_styled_spans(
                        4,
                        vec![
                            Span::styled("  │ ", Style::default().fg(text_faint_color())),
                            Span::styled(
                                chunk,
                                text_muted_style().add_modifier(Modifier::ITALIC),
                            ),
                        ],
                        (idx > 0).then_some(""),
                    ));
                }
            }
            lines.push(RenderedLine::empty());
        }
        TranscriptItem::Assistant { text, actor } => {
            if let Some(actor) = actor.as_deref().filter(|a| !a.is_empty()) {
                lines.push(RenderedLine::from_styled_spans(
                    2,
                    vec![
                        Span::styled("  ", Style::default().fg(text_faint_color())),
                        Span::styled(actor.to_owned(), Style::default().fg(text_faint_color())),
                    ],
                    None,
                ));
            }
            let mut md = render_markdown_wrapped(text, wrap_width);
            code_blocks.append(&mut md.code_blocks);
            lines.extend(md.lines);
            lines.push(RenderedLine::empty());
        }
        TranscriptItem::Tool {
            call_id,
            title,
            status,
            actor,
            input,
            output,
            exit_code,
            command,
            target,
            locations,
            diffs,
            ..
        } => {
            let expanded = full_detail || state.streaming.expanded_tool_cards.contains(call_id);
            let focused = state.streaming.focused_tool_card.as_deref() == Some(call_id.as_str());
            let (glyph, color) = match status.as_str() {
                "completed" | "done" | "ok" => ("✓", ok_color()),
                "failed" | "error" => ("×", err_color()),
                "cancelled" => ("⊘", warn_color()),
                "waiting" | "pending" | "queued" | "paused" => {
                    ("◌", crate::tui_app::theme::text_muted_color())
                }
                _ => ("●", tool_color()),
            };
            let display = tool_display_text(title, command.as_deref(), target.as_deref(), locations);
            let status_label = match exit_code {
                Some(code) => t!(app::EXIT_CODE, code = code).into_owned(),
                None => status.clone(),
            };
            let actor_label = actor
                .as_deref()
                .filter(|actor| state.session.orchestration.is_some() && !actor.is_empty());
            append_tool_header(
                &mut lines,
                wrap_width,
                glyph,
                color,
                &display,
                &status_label,
                actor_label,
                call_id,
                focused,
            );
            let detail_lines = tool_detail_lines(input.as_deref(), output, diffs, expanded);
            let visible_indices = if expanded {
                (0..detail_lines.len()).collect()
            } else {
                concise_detail_indices(&detail_lines, status)
            };
            let detail_width = wrap_width.saturating_sub(4).max(8);
            for index in &visible_indices {
                let detail = &detail_lines[*index];
                for (chunk_index, chunk) in wrap_source_plain(&detail.text, detail_width).into_iter().enumerate() {
                    let style = match detail.kind {
                        ToolLineKind::Input => Style::default().fg(text_faint_color()),
                        ToolLineKind::Output => text_muted_style(),
                        ToolLineKind::DiffMeta => Style::default().fg(text_faint_color()),
                        ToolLineKind::DiffAdd => Style::default().fg(ok_color()),
                        ToolLineKind::DiffRemove => Style::default().fg(err_color()),
                    };
                    lines.push(RenderedLine::from_styled_spans(
                        4,
                        vec![
                            Span::styled("  │ ", Style::default().fg(text_faint_color())),
                            Span::styled(chunk, style),
                        ],
                        (chunk_index > 0).then_some(""),
                    ));
                }
            }
            let hidden_input = if expanded {
                0
            } else {
                input
                    .as_deref()
                    .filter(|input| !input.trim().is_empty())
                    .map(|input| input.lines().count())
                    .unwrap_or(0)
            };
            let hidden = detail_lines
                .len()
                .saturating_sub(visible_indices.len())
                .saturating_add(hidden_input);
            if hidden > 0 && !expanded {
                let label = t!(app::TOOL_MORE_LINES, count = hidden).into_owned();
                lines.push(
                    RenderedLine::from_styled_spans(
                        4,
                        vec![
                            Span::styled("  ▸ ", Style::default().fg(text_faint_color())),
                            Span::styled(label, Style::default().fg(text_faint_color())),
                        ],
                        None,
                    )
                    .with_tool_card_key(call_id),
                );
            } else if expanded && detail_lines.len() > 5 && !full_detail {
                let label = t!(app::TOOL_FEWER_LINES).into_owned();
                lines.push(
                    RenderedLine::from_styled_spans(
                        4,
                        vec![
                            Span::styled("  ▾ ", Style::default().fg(text_faint_color())),
                            Span::styled(label, Style::default().fg(text_faint_color())),
                        ],
                        None,
                    )
                    .with_tool_card_key(call_id),
                );
            }
        }
        TranscriptItem::WorkerAnchor(_) => {}
        TranscriptItem::System(text) => {
            let clean = crate::tui_app::text_sanitize::sanitize_terminal_text(text);
            let body_w = wrap_width.saturating_sub(4).max(8);
            for (li, raw_line) in clean.lines().enumerate() {
                for (ri, wrapped) in wrap_source_plain(raw_line, body_w).into_iter().enumerate() {
                    let prefix = if li == 0 && ri == 0 { "  · " } else { "    " };
                    lines.push(RenderedLine::plain(
                        Line::from(vec![
                            Span::styled(prefix, Style::default().fg(text_faint_color())),
                            Span::styled(wrapped.clone(), text_muted_style()),
                        ]),
                        wrapped,
                        4,
                        None,
                    ));
                }
            }
            lines.push(RenderedLine::empty());
        }
    }
    (lines, code_blocks)
}

#[derive(Clone, Copy)]
enum ToolLineKind {
    Input,
    Output,
    DiffMeta,
    DiffAdd,
    DiffRemove,
}

struct ToolLine {
    text: String,
    kind: ToolLineKind,
}

fn tool_display_text(
    title: &str,
    command: Option<&str>,
    target: Option<&str>,
    locations: &[String],
) -> String {
    if let Some(command) = command.filter(|command| !command.trim().is_empty()) {
        return format!(
            "$ {}",
            crate::tui_app::text_sanitize::sanitize_terminal_text(command)
        );
    }
    let clean_title = crate::tui_app::text_sanitize::sanitize_single_line(title);
    if let Some(target) = target.filter(|target| !target.trim().is_empty()) {
        return format!(
            "{clean_title} {}",
            crate::tui_app::text_sanitize::sanitize_terminal_text(target)
        );
    }
    if let Some(location) = locations.first().filter(|location| !location.trim().is_empty()) {
        return format!("{clean_title} {location}");
    }
    clean_title
}

fn append_tool_header(
    lines: &mut Vec<RenderedLine>,
    wrap_width: usize,
    glyph: &str,
    color: ratatui::style::Color,
    display: &str,
    status_label: &str,
    actor: Option<&str>,
    call_id: &str,
    focused: bool,
) {
    let suffix = match actor {
        Some(actor) => format!("  {status_label} · {actor}"),
        None => format!("  {status_label}"),
    };
    let display_style = if focused {
        accent_style().add_modifier(Modifier::BOLD)
    } else {
        text_muted_style()
    };
    let body_width = wrap_width.saturating_sub(4).max(8);
    let first_width = body_width.saturating_sub(suffix.width()).max(8);
    let raw_lines: Vec<&str> = if display.is_empty() {
        vec![""]
    } else {
        display.lines().collect()
    };
    let mut first_line = true;
    for raw in raw_lines {
        let width = if first_line { first_width } else { body_width };
        let chunks = wrap_source_plain(raw, width);
        for (chunk_index, chunk) in chunks.into_iter().enumerate() {
            if first_line && chunk_index == 0 {
                lines.push(
                    RenderedLine::from_styled_spans(
                        4,
                        vec![
                            Span::styled(format!("  {glyph} "), Style::default().fg(color)),
                            Span::styled(chunk, display_style),
                            Span::styled(suffix.clone(), Style::default().fg(text_faint_color())),
                        ],
                        None,
                    )
                    .with_tool_card_key(call_id),
                );
            } else {
                lines.push(
                    RenderedLine::from_styled_spans(
                        4,
                        vec![
                            Span::styled("    ", Style::default().fg(text_faint_color())),
                            Span::styled(chunk, display_style),
                        ],
                        (chunk_index > 0).then_some(""),
                    )
                    .with_tool_card_key(call_id),
                );
            }
        }
        first_line = false;
    }
}

fn tool_detail_lines(
    input: Option<&str>,
    output: &str,
    diffs: &[crate::tui_app::state::ToolDiff],
    expanded: bool,
) -> Vec<ToolLine> {
    let mut lines = Vec::new();
    if expanded
        && let Some(input) = input.filter(|input| !input.trim().is_empty())
    {
        for line in input.lines() {
            lines.push(ToolLine {
                text: crate::tui_app::text_sanitize::sanitize_terminal_text(line),
                kind: ToolLineKind::Input,
            });
        }
    }
    let output = crate::tui_app::text_sanitize::sanitize_terminal_text(output);
    for line in output.lines() {
        lines.push(ToolLine {
            text: line.to_owned(),
            kind: ToolLineKind::Output,
        });
    }
    for diff in diffs {
        lines.extend(diff_detail_lines(diff));
    }
    while lines.last().is_some_and(|line| line.text.trim().is_empty()) {
        lines.pop();
    }
    lines
}

fn diff_detail_lines(diff: &crate::tui_app::state::ToolDiff) -> Vec<ToolLine> {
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
    while suffix < old_lines.len().saturating_sub(prefix).min(new_lines.len().saturating_sub(prefix))
        && old_lines[old_lines.len() - 1 - suffix] == new_lines[new_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let old_end = old_lines.len().saturating_sub(suffix);
    let new_end = new_lines.len().saturating_sub(suffix);
    let changed = old_end.saturating_sub(prefix).max(new_end.saturating_sub(prefix));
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

fn concise_detail_indices(lines: &[ToolLine], status: &str) -> Vec<usize> {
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

fn append_streaming(
    state: &TuiState,
    wrap_width: usize,
    lines: &mut Vec<RenderedLine>,
    code_blocks: &mut Vec<String>,
) {
    let stream_actor = state
        .streaming.streaming_actor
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
            && state.streaming.worker_streaming.contains_key(&node.session_id)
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
    let expanded = state.streaming.full_detail || state.streaming.expanded_streaming_thoughts.contains(key);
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
                Span::styled(format!("  {disclosure} "), Style::default().fg(text_faint_color())),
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
