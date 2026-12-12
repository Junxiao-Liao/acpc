use acpc_protocol::approvals::PermissionCard;
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, BorderType, Borders, Clear, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState,
    Wrap,
};
use unicode_width::UnicodeWidthStr;

use crate::tui_app::commands::{SlashCommand, match_slash_commands};
use crate::tui_app::markdown::render_markdown;
use crate::tui_app::render_overlays::render_overlay;
use crate::tui_app::state::{TranscriptItem, TuiState};
use crate::tui_app::theme::{
    ACCENT, BORDER, ERR_COLOR, OK_COLOR, ROW_FOCUS_BG, SPINNER, TEXT, TEXT_FAINT, TEXT_MUTED,
    TOOL_COLOR, USER_COLOR, WARN_COLOR,
};

pub fn draw(frame: &mut Frame<'_>, state: &TuiState) {
    let area = frame.area();
    if area.width < 10 || area.height < 6 {
        return;
    }

    let approval_height = if state.pending_permissions.is_empty() {
        0
    } else {
        4
    };
    let notice_height =
        if approval_height == 0 && (!state.pending_forms.is_empty() || !state.notice.is_empty()) {
            1
        } else {
            0
        };
    let composer_max = (area.height / 3).clamp(1, 6) as usize;
    let composer_rows = state
        .editor
        .visual_height(area.width as usize, composer_max);

    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(4),
            Constraint::Length(approval_height),
            Constraint::Length(notice_height),
            Constraint::Length(1),
            Constraint::Length(composer_rows),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(area);

    let body_area = vertical[0];
    let approval_area = vertical[1];
    let notice_area = vertical[2];
    let top_rule_area = vertical[3];
    let composer_area = vertical[4];
    let bottom_rule_area = vertical[5];
    let status_area = vertical[6];

    render_body(frame, body_area, state);
    if approval_height > 0
        && let Some(card) = state.pending_permissions.first()
    {
        render_approval_card(frame, approval_area, card, state.approval_selected);
    } else if notice_height > 0 {
        render_notice_line(frame, notice_area, state);
    }

    let rule = "─".repeat(area.width as usize);
    let rule_color = if state.active_turn.is_some() {
        ACCENT
    } else {
        BORDER
    };
    frame.render_widget(
        Paragraph::new(Span::styled(rule.clone(), Style::default().fg(rule_color))),
        top_rule_area,
    );
    frame.render_widget(
        Paragraph::new(Span::styled(rule, Style::default().fg(BORDER))),
        bottom_rule_area,
    );

    let placeholder = if state.logical_session_id.is_none() {
        "Configure a harness with /harnesses to start"
    } else if state.active_turn.is_some() {
        "Type to queue a follow-up prompt (Esc to cancel active turn)"
    } else {
        "Ask anything...  (/model, /fusion, /harnesses, /resume, /help)"
    };
    let composer_focused = state.overlay.is_none();
    let rendered = state.editor.render(
        composer_area.width as usize,
        composer_area.height as usize,
        composer_focused,
        placeholder,
    );
    frame.render_widget(Paragraph::new(rendered.lines), composer_area);
    render_status_bar(frame, status_area, state);

    if state.overlay.is_none() {
        let matches = match_slash_commands(state.editor.text());
        if !matches.is_empty() {
            render_slash_popup(frame, top_rule_area, &matches, state.slash_selected);
        }
        if state.pending_permissions.is_empty() || !state.editor.is_empty() {
            frame.set_cursor_position((
                composer_area.x.saturating_add(rendered.cursor_col),
                composer_area.y.saturating_add(rendered.cursor_row),
            ));
        }
    } else if let Some(overlay) = &state.overlay {
        render_overlay(frame, area, state, overlay);
    }
}

fn render_body(frame: &mut Frame<'_>, area: Rect, state: &TuiState) {
    if state.show_workers_pane && area.width >= 82 {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(72), Constraint::Percentage(28)])
            .split(area);
        render_transcript(frame, cols[0], state);
        render_workers(frame, cols[1], state);
    } else {
        render_transcript(frame, area, state);
    }
}

fn render_transcript(frame: &mut Frame<'_>, area: Rect, state: &TuiState) {
    if state.transcript.is_empty()
        && state.streaming_assistant.is_empty()
        && state.streaming_thought.is_empty()
    {
        render_welcome(frame, area, state);
        return;
    }

    let mut lines: Vec<Line<'static>> = Vec::new();
    for item in &state.transcript {
        match item {
            TranscriptItem::User(text) => {
                for (idx, line) in text.lines().enumerate() {
                    let prefix = if idx == 0 { "› " } else { "  " };
                    lines.push(Line::from(vec![
                        Span::styled(
                            prefix,
                            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(
                            line.to_owned(),
                            Style::default().fg(USER_COLOR).add_modifier(Modifier::BOLD),
                        ),
                    ]));
                }
                lines.push(Line::raw(""));
            }
            TranscriptItem::Thought(text) => {
                lines.push(Line::from(Span::styled(
                    "  thinking",
                    Style::default()
                        .fg(TEXT_FAINT)
                        .add_modifier(Modifier::ITALIC),
                )));
                for line in text.lines() {
                    lines.push(Line::from(vec![
                        Span::styled("  │ ", Style::default().fg(TEXT_FAINT)),
                        Span::styled(
                            line.to_owned(),
                            Style::default()
                                .fg(TEXT_MUTED)
                                .add_modifier(Modifier::ITALIC),
                        ),
                    ]));
                }
                lines.push(Line::raw(""));
            }
            TranscriptItem::Assistant(text) => {
                for md_line in render_markdown(text) {
                    let mut spans = vec![Span::raw("  ")];
                    spans.extend(md_line.spans);
                    lines.push(Line::from(spans));
                }
                lines.push(Line::raw(""));
            }
            TranscriptItem::Tool { title, status, .. } => {
                let (glyph, color) = match status.as_str() {
                    "completed" | "done" | "ok" => ("✓", OK_COLOR),
                    "failed" | "error" => ("✗", ERR_COLOR),
                    "cancelled" => ("○", WARN_COLOR),
                    _ => (SPINNER[(state.tick as usize) % SPINNER.len()], TOOL_COLOR),
                };
                lines.push(Line::from(vec![
                    Span::styled(format!("  {glyph} "), Style::default().fg(color)),
                    Span::styled(title.clone(), Style::default().fg(TEXT_MUTED)),
                    Span::styled(format!("  [{status}]"), Style::default().fg(TEXT_FAINT)),
                ]));
            }
            TranscriptItem::System(text) => {
                lines.push(Line::from(vec![
                    Span::styled("  · ", Style::default().fg(TEXT_FAINT)),
                    Span::styled(text.clone(), Style::default().fg(TEXT_MUTED)),
                ]));
                lines.push(Line::raw(""));
            }
        }
    }

    if !state.streaming_thought.is_empty() {
        lines.push(Line::from(Span::styled(
            "  thinking…",
            Style::default()
                .fg(TEXT_FAINT)
                .add_modifier(Modifier::ITALIC),
        )));
        for line in state.streaming_thought.lines() {
            lines.push(Line::from(vec![
                Span::styled("  │ ", Style::default().fg(TEXT_FAINT)),
                Span::styled(
                    line.to_owned(),
                    Style::default()
                        .fg(TEXT_MUTED)
                        .add_modifier(Modifier::ITALIC),
                ),
            ]));
        }
    }
    if !state.streaming_assistant.is_empty() {
        for md_line in render_markdown(&state.streaming_assistant) {
            let mut spans = vec![Span::raw("  ")];
            spans.extend(md_line.spans);
            lines.push(Line::from(spans));
        }
    } else if state.active_turn.is_some() {
        let spinner = SPINNER[(state.tick as usize) % SPINNER.len()];
        let elapsed = state
            .turn_started_at
            .map(|start| format!(" ({}s)", start.elapsed().as_secs()))
            .unwrap_or_default();
        lines.push(Line::from(vec![
            Span::styled(format!("  {spinner} "), Style::default().fg(ACCENT)),
            Span::styled(
                format!("Working{elapsed}..."),
                Style::default().fg(TEXT_MUTED),
            ),
        ]));
    }

    let content_area = Rect {
        width: area.width.saturating_sub(1),
        ..area
    };
    let rail_area = Rect {
        x: area.x.saturating_add(content_area.width),
        width: u16::from(area.width > 1),
        ..area
    };
    let wrap_width = content_area.width.max(1) as usize;
    let total_visual_lines: usize = lines
        .iter()
        .map(|line| {
            let w = line.width();
            if w == 0 { 1 } else { w.div_ceil(wrap_width) }
        })
        .sum();
    let viewport_h = content_area.height as usize;
    let max_scroll = total_visual_lines.saturating_sub(viewport_h);
    let scroll = max_scroll
        .saturating_sub(state.scroll_from_bottom as usize)
        .min(u16::MAX as usize) as u16;

    frame.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .scroll((scroll, 0)),
        content_area,
    );
    if max_scroll > 0 && rail_area.width > 0 {
        let mut sb = ScrollbarState::new(max_scroll).position(scroll as usize);
        frame.render_stateful_widget(
            Scrollbar::new(ScrollbarOrientation::VerticalRight)
                .thumb_style(Style::default().fg(ACCENT))
                .track_style(Style::default().fg(TEXT_FAINT)),
            rail_area,
            &mut sb,
        );
    }
}

fn render_welcome(frame: &mut Frame<'_>, area: Rect, state: &TuiState) {
    let model = state.controls.current_model.as_deref().unwrap_or("default");
    let harness_label = if state.harness.is_empty() {
        "none configured".to_owned()
    } else {
        format!("{} ({model})", state.harness)
    };
    let cwd = state.local_cwd.display().to_string();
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
            Span::styled(harness_label, Style::default().fg(TEXT)),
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
        Line::from(vec![
            Span::styled("  Quick commands  ", Style::default().fg(TEXT_FAINT)),
            Span::styled("/model", Style::default().fg(ACCENT)),
            Span::styled(" or ", Style::default().fg(TEXT_FAINT)),
            Span::styled("/fusion", Style::default().fg(ACCENT)),
            Span::styled(" tiers · ", Style::default().fg(TEXT_MUTED)),
            Span::styled("/harnesses", Style::default().fg(ACCENT)),
            Span::styled(" setup · ", Style::default().fg(TEXT_MUTED)),
            Span::styled("/resume", Style::default().fg(ACCENT)),
            Span::styled(" sessions · ", Style::default().fg(TEXT_MUTED)),
            Span::styled("/help", Style::default().fg(ACCENT)),
        ]),
    ];
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), area);
}

fn render_workers(frame: &mut Frame<'_>, area: Rect, state: &TuiState) {
    let mut lines: Vec<Line<'static>> = Vec::new();
    if state.workers.is_empty() {
        lines.push(Line::from(Span::styled(
            "No active workers yet.",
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
                    card.title.clone(),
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
    let block = Block::default()
        .borders(Borders::LEFT)
        .border_style(Style::default().fg(BORDER))
        .title(Span::styled(
            " Workers ",
            Style::default().fg(TEXT_MUTED).add_modifier(Modifier::BOLD),
        ));
    frame.render_widget(
        Paragraph::new(lines)
            .block(block)
            .wrap(Wrap { trim: false }),
        area,
    );
}

fn render_approval_card(frame: &mut Frame<'_>, area: Rect, card: &PermissionCard, selected: usize) {
    let choices = approval_choices(card);
    let mut button_spans = vec![Span::raw("  ")];
    for (idx, (key, label)) in choices.iter().enumerate() {
        let style = if idx == selected.min(choices.len().saturating_sub(1)) {
            Style::default()
                .fg(Color::Black)
                .bg(ACCENT)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(TEXT_MUTED)
        };
        button_spans.push(Span::styled(format!(" [{key}] {label} "), style));
        button_spans.push(Span::raw(" "));
    }
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(WARN_COLOR))
        .title(Span::styled(
            " Approval Required (←→ / Enter or hotkey) ",
            Style::default().fg(WARN_COLOR).add_modifier(Modifier::BOLD),
        ));
    let lines = vec![
        Line::from(Span::styled(
            format!("  {}", card.title),
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        )),
        Line::from(button_spans),
    ];
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

pub fn approval_choices(card: &PermissionCard) -> Vec<(&'static str, &'static str)> {
    let mut list = Vec::new();
    if card.can_approve {
        list.push(("y", "Approve"));
    }
    if card.can_always_this_session {
        list.push(("a", "Always"));
    }
    list.push(("n", "Deny"));
    list.push(("Esc", "Cancel"));
    list
}

fn render_notice_line(frame: &mut Frame<'_>, area: Rect, state: &TuiState) {
    let (text, color) = if let Some(form) = state.pending_forms.first() {
        (
            format!("  Form requested: {}  [Ctrl+F open form]", form.message),
            WARN_COLOR,
        )
    } else {
        (format!("  {}", state.notice), TEXT_MUTED)
    };
    frame.render_widget(
        Paragraph::new(Span::styled(text, Style::default().fg(color))),
        area,
    );
}

fn render_status_bar(frame: &mut Frame<'_>, area: Rect, state: &TuiState) {
    let model = state.controls.current_model.as_deref().unwrap_or("default");
    let mut left_parts = vec![
        Span::styled(
            " acpc",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ),
        Span::styled(" · ", Style::default().fg(TEXT_FAINT)),
        Span::styled(
            if state.harness.is_empty() {
                "no-harness".to_owned()
            } else {
                state.harness.clone()
            },
            Style::default().fg(TEXT),
        ),
        Span::styled(format!(" ({model})"), Style::default().fg(TEXT_MUTED)),
        Span::styled(" · ", Style::default().fg(TEXT_FAINT)),
        Span::styled(state.tier_summary(), Style::default().fg(TOOL_COLOR)),
    ];
    if state.active_turn.is_some() {
        let spinner = SPINNER[(state.tick as usize) % SPINNER.len()];
        let elapsed = state
            .turn_started_at
            .map(|start| format!("{}s", start.elapsed().as_secs()))
            .unwrap_or_default();
        left_parts.push(Span::styled(" · ", Style::default().fg(TEXT_FAINT)));
        left_parts.push(Span::styled(
            format!("{spinner} {elapsed}"),
            Style::default().fg(ACCENT),
        ));
    }
    if state.queued_count > 0 {
        left_parts.push(Span::styled(
            format!(" · {} queued", state.queued_count),
            Style::default().fg(WARN_COLOR),
        ));
    }
    if state.bridge_active {
        left_parts.push(Span::styled(" · bridge", Style::default().fg(OK_COLOR)));
    }
    if !state.usage_summary.is_empty() {
        left_parts.push(Span::styled(" · ", Style::default().fg(TEXT_FAINT)));
        left_parts.push(Span::styled(
            state.usage_summary.clone(),
            Style::default().fg(TEXT_MUTED),
        ));
    }

    let right_text = if state.scroll_from_bottom > 0 {
        "↓ End latest · /help ".to_owned()
    } else {
        "Ctrl+P fusion · Ctrl+O harnesses · /help ".to_owned()
    };

    let left_line = Line::from(left_parts);
    let width = area.width as usize;
    let left_w = left_line.width();
    let right_w = right_text.width();
    let mut final_spans = left_line.spans;
    if left_w + right_w < width {
        final_spans.push(Span::raw(" ".repeat(width - left_w - right_w)));
        final_spans.push(Span::styled(right_text, Style::default().fg(TEXT_FAINT)));
    }
    frame.render_widget(Paragraph::new(Line::from(final_spans)), area);
}

fn render_slash_popup(
    frame: &mut Frame<'_>,
    anchor: Rect,
    matches: &[&'static SlashCommand],
    selected: usize,
) {
    let visible = matches.len().min(8);
    let height = visible as u16 + 2;
    if anchor.y < height {
        return;
    }
    let width = anchor.width.clamp(24, 72);
    let popup = Rect::new(anchor.x, anchor.y - height, width, height);
    frame.render_widget(Clear, popup);

    let focused = selected.min(matches.len().saturating_sub(1));
    let start = focused.saturating_sub(visible.saturating_sub(1));
    let mut lines = Vec::with_capacity(visible);
    for (offset, cmd) in matches[start..start + visible].iter().enumerate() {
        let is_sel = start + offset == focused;
        let bg = if is_sel { ROW_FOCUS_BG } else { Color::Reset };
        let marker = if is_sel { "› " } else { "  " };
        let name_col = format!("{:<14}", cmd.name);
        lines.push(Line::from(vec![
            Span::styled(marker, Style::default().fg(ACCENT).bg(bg)),
            Span::styled(
                name_col,
                Style::default()
                    .fg(if is_sel { ACCENT } else { TEXT })
                    .bg(bg)
                    .add_modifier(if is_sel {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
                    }),
            ),
            Span::styled(cmd.description, Style::default().fg(TEXT_MUTED).bg(bg)),
        ]));
    }
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(BORDER))
        .title(Span::styled(
            " Commands (Tab complete, Enter run) ",
            Style::default().fg(TEXT_MUTED),
        ));
    frame.render_widget(Paragraph::new(lines).block(block), popup);
}
