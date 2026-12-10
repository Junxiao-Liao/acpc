use acpc_protocol::capabilities::HarnessLoginStatus;
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, BorderType, Borders, Clear, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState,
    Wrap,
};

use crate::tui_app::state::{Overlay, TranscriptRole, TuiState};

const ACCENT: Color = Color::Rgb(196, 120, 72);
const MUTED: Color = Color::Rgb(138, 134, 128);
const USER_COLOR: Color = Color::Rgb(224, 186, 134);
const TOOL_COLOR: Color = Color::Rgb(126, 178, 174);
const WARN_COLOR: Color = Color::Rgb(224, 152, 86);
const OK_COLOR: Color = Color::Rgb(124, 186, 132);

pub fn draw(frame: &mut Frame<'_>, state: &TuiState) {
    let area = frame.area();
    let has_banner = !state.pending_permissions.is_empty()
        || !state.pending_forms.is_empty()
        || !state.notice.is_empty();
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(6),
            Constraint::Length(if has_banner { 3 } else { 0 }),
            Constraint::Length(5),
        ])
        .split(area);

    render_header(frame, vertical[0], state);
    render_body(frame, vertical[1], state);
    if has_banner {
        render_banner(frame, vertical[2], state);
    }
    render_composer(frame, vertical[3], state);

    if let Some(overlay) = &state.overlay {
        render_overlay(frame, area, state, overlay);
    }
}

fn render_header(frame: &mut Frame<'_>, area: Rect, state: &TuiState) {
    let short_id = &state.logical_session_id.to_string()[..8];
    let model = state.controls.current_model.as_deref().unwrap_or("default");
    let mut spans = vec![
        Span::styled(
            " acpc ",
            Style::default()
                .fg(Color::Black)
                .bg(ACCENT)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(format!(" {} ", state.harness)),
        Span::styled(format!("model:{model} "), Style::default().fg(MUTED)),
        Span::styled(
            format!("[{}] ", state.tier_label),
            Style::default().fg(TOOL_COLOR),
        ),
        Span::styled(format!("#{short_id} "), Style::default().fg(MUTED)),
    ];
    if state.bridge_active {
        spans.push(Span::styled("bridge:live ", Style::default().fg(OK_COLOR)));
    }
    if !state.usage_summary.is_empty() {
        spans.push(Span::styled(
            format!("{} ", state.usage_summary),
            Style::default().fg(MUTED),
        ));
    }
    spans.push(Span::styled(
        "Ctrl+H help | Ctrl+K model | Ctrl+S switch | Ctrl+W workers | Ctrl+C quit",
        Style::default().fg(MUTED),
    ));
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn render_body(frame: &mut Frame<'_>, area: Rect, state: &TuiState) {
    if state.show_workers_pane && area.width >= 76 {
        let columns = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(70), Constraint::Percentage(30)])
            .split(area);
        render_transcript(frame, columns[0], state);
        render_workers(frame, columns[1], state);
    } else {
        render_transcript(frame, area, state);
    }
}

fn render_transcript(frame: &mut Frame<'_>, area: Rect, state: &TuiState) {
    let mut lines: Vec<Line<'_>> = Vec::new();
    if state.transcript.is_empty() && state.streaming_assistant.is_empty() {
        lines.push(Line::from(Span::styled(
            "Type a prompt below, or use /switch, /model, /research, /login, /help.",
            Style::default().fg(MUTED),
        )));
    }
    for item in &state.transcript {
        let (prefix, style) = match item.role {
            TranscriptRole::User => (
                "you> ",
                Style::default().fg(USER_COLOR).add_modifier(Modifier::BOLD),
            ),
            TranscriptRole::Assistant => ("agent> ", Style::default().fg(Color::Reset)),
            TranscriptRole::Tool => ("tool> ", Style::default().fg(TOOL_COLOR)),
            TranscriptRole::System => ("sys> ", Style::default().fg(MUTED)),
        };
        for (idx, line) in item.text.lines().enumerate() {
            if idx == 0 {
                lines.push(Line::from(vec![
                    Span::styled(prefix, style),
                    Span::styled(line.to_owned(), style),
                ]));
            } else {
                let gutter = match item.role {
                    TranscriptRole::System => "│ ",
                    _ => "╎ ",
                };
                lines.push(Line::from(vec![
                    Span::styled(gutter, Style::default().fg(MUTED)),
                    Span::styled(line.to_owned(), style),
                ]));
            }
        }
        lines.push(Line::raw(""));
    }
    if !state.streaming_assistant.is_empty() {
        for (idx, line) in state.streaming_assistant.lines().enumerate() {
            if idx == 0 {
                lines.push(Line::from(vec![
                    Span::styled("agent> ", Style::default().fg(ACCENT)),
                    Span::raw(line.to_owned()),
                ]));
            } else {
                lines.push(Line::raw(format!("  {line}")));
            }
        }
    }
    let inner_height = area.height.saturating_sub(2) as usize;
    let total_lines = lines.len();
    let max_scroll = total_lines.saturating_sub(inner_height);
    let scroll = max_scroll
        .saturating_sub(state.scroll_from_bottom as usize)
        .min(u16::MAX as usize) as u16;
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(MUTED))
        .title(" Transcript ");
    let inner_area = block.inner(area);
    let content_area = Rect {
        width: inner_area.width.saturating_sub(1),
        ..inner_area
    };
    let rail_area = Rect {
        x: inner_area.x.saturating_add(content_area.width),
        width: usize::from(inner_area.width > 0) as u16,
        ..inner_area
    };
    frame.render_widget(block, area);
    let paragraph = Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .scroll((scroll, 0));
    frame.render_widget(paragraph, content_area);
    if max_scroll > 0 && rail_area.width > 0 {
        let mut scrollbar_state = ScrollbarState::new(max_scroll).position(scroll as usize);
        frame.render_stateful_widget(
            Scrollbar::new(ScrollbarOrientation::VerticalRight)
                .thumb_style(Style::default().fg(ACCENT))
                .track_style(Style::default().fg(MUTED)),
            rail_area,
            &mut scrollbar_state,
        );
    }
}

fn render_workers(frame: &mut Frame<'_>, area: Rect, state: &TuiState) {
    let mut lines: Vec<Line<'_>> = Vec::new();
    if state.workers.is_empty() {
        lines.push(Line::from(Span::styled(
            "No active workers.",
            Style::default().fg(MUTED),
        )));
    } else {
        for card in state.workers.values() {
            lines.push(Line::from(vec![
                Span::styled(
                    &card.id,
                    Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!(" [{}]", card.status),
                    Style::default().fg(TOOL_COLOR),
                ),
            ]));
            if !card.summary.is_empty() {
                lines.push(Line::from(Span::styled(
                    format!("  {}", card.summary),
                    Style::default().fg(MUTED),
                )));
            }
            lines.push(Line::raw(""));
        }
    }
    if !state.usage_summary.is_empty() {
        lines.push(Line::from(Span::styled(
            format!("Usage: {}", state.usage_summary),
            Style::default().fg(OK_COLOR),
        )));
    }
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(MUTED))
        .title(" Workers & Usage ");
    frame.render_widget(
        Paragraph::new(lines)
            .block(block)
            .wrap(Wrap { trim: false }),
        area,
    );
}

fn render_banner(frame: &mut Frame<'_>, area: Rect, state: &TuiState) {
    let text = if let Some(card) = state.pending_permissions.first() {
        format!(
            "APPROVAL: {}  [Alt+A approve | Alt+D deny | Alt+S always | Alt+C cancel]",
            card.title
        )
    } else if let Some(form) = state.pending_forms.first() {
        format!("FORM: {}  [Ctrl+F open form]", form.message)
    } else {
        state.notice.clone()
    };
    let color = if !state.pending_permissions.is_empty() || !state.pending_forms.is_empty() {
        WARN_COLOR
    } else {
        MUTED
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(color));
    frame.render_widget(
        Paragraph::new(text)
            .style(Style::default().fg(color))
            .block(block)
            .wrap(Wrap { trim: true }),
        area,
    );
}

fn render_composer(frame: &mut Frame<'_>, area: Rect, state: &TuiState) {
    let status = match (state.active_turn.is_some(), state.queued_count) {
        (true, 0) => " Running (Ctrl+X cancel) ".to_owned(),
        (true, q) => format!(" Running | {q} queued (Ctrl+X cancel) "),
        (false, 0) => " Prompt (Enter send, /help commands) ".to_owned(),
        (false, q) => format!(" {q} queued "),
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(ACCENT))
        .title(status);
    let paragraph = Paragraph::new(state.composer.as_str())
        .block(block)
        .wrap(Wrap { trim: false });
    frame.render_widget(paragraph, area);
}

fn render_overlay(frame: &mut Frame<'_>, area: Rect, state: &TuiState, overlay: &Overlay) {
    let popup = centered_rect(72, 65, area);
    frame.render_widget(Clear, popup);
    let (title, lines) = match overlay {
        Overlay::Help => (
            " Help (Esc close) ".to_owned(),
            vec![
                Line::raw("Slash commands:"),
                Line::raw("  /switch [harness]   Switch active harness with Semantic Handoff"),
                Line::raw("  /model [query]      Choose model on search (type to filter)"),
                Line::raw("  /research [topic]   Launch /research with depth selection"),
                Line::raw("  /login              Run configured harness login flow"),
                Line::raw("  /cancel-turn        Cancel the active turn"),
                Line::raw("  /approve /deny /always-this-session  Resolve pending approval"),
                Line::raw("  /quit               Exit acpc cleanly"),
                Line::raw(""),
                Line::raw("Keys: Enter send | Ctrl+X cancel | Ctrl+W workers | PgUp/PgDn scroll"),
            ],
        ),
        Overlay::ModelSearch { query, selected } => {
            let result = state.controls.search_models(query);
            let mut lines = vec![
                Line::from(vec![
                    Span::styled("Search: ", Style::default().fg(ACCENT)),
                    Span::raw(query.clone()),
                ]),
                Line::raw(""),
            ];
            if let Some(guidance) = result.guidance {
                lines.push(Line::from(Span::styled(
                    guidance,
                    Style::default().fg(MUTED),
                )));
                lines.push(Line::from(Span::styled(
                    format!(
                        "{} model(s) advertised by this harness.",
                        result.total_available
                    ),
                    Style::default().fg(MUTED),
                )));
            } else if result.matches.is_empty() {
                lines.push(Line::from(Span::styled(
                    "No matching models.",
                    Style::default().fg(WARN_COLOR),
                )));
            } else {
                for (index, model) in result.matches.iter().enumerate() {
                    let style = if index == *selected {
                        Style::default().fg(Color::Black).bg(ACCENT)
                    } else {
                        Style::default()
                    };
                    lines.push(Line::from(Span::styled(
                        format!(" {} ({})", model.name, model.id),
                        style,
                    )));
                }
            }
            (
                " Choose Model on Search (Enter select, Esc close) ".to_owned(),
                lines,
            )
        }
        Overlay::SwitchHarness {
            harnesses,
            selected,
        } => {
            let mut lines = vec![
                Line::raw("Select target harness (Semantic Handoff):"),
                Line::raw(""),
            ];
            for (index, harness) in harnesses.iter().enumerate() {
                let style = if index == *selected {
                    Style::default().fg(Color::Black).bg(ACCENT)
                } else {
                    Style::default()
                };
                let marker = if harness == &state.harness {
                    " (active)"
                } else {
                    ""
                };
                lines.push(Line::from(Span::styled(
                    format!(" {harness}{marker}"),
                    style,
                )));
            }
            (
                " Switch Harness (Enter switch, Esc close) ".to_owned(),
                lines,
            )
        }
        Overlay::Research { depth, topic } => {
            let lines = vec![
                Line::from(vec![
                    Span::styled("Depth (Tab to cycle): ", Style::default().fg(ACCENT)),
                    Span::styled(depth.as_str().to_owned(), Style::default().fg(OK_COLOR)),
                ]),
                Line::raw(""),
                Line::from(vec![
                    Span::styled("Topic: ", Style::default().fg(ACCENT)),
                    Span::raw(topic.clone()),
                ]),
                Line::raw(""),
                Line::from(Span::styled(
                    if state.controls.supports_research {
                        "Press Enter to start /research."
                    } else {
                        "Current harness does not advertise /research; submitting sends plain prompt."
                    },
                    Style::default().fg(MUTED),
                )),
            ];
            (
                " Research Run (Tab depth, Enter run, Esc close) ".to_owned(),
                lines,
            )
        }
        Overlay::Login { harness, status } => {
            let mut lines = vec![Line::raw(format!("Harness: {harness}")), Line::raw("")];
            match status {
                HarnessLoginStatus::Pending => lines.push(Line::raw("Starting login flow...")),
                HarnessLoginStatus::AwaitingUser { url, code, message } => {
                    if let Some(url) = url {
                        lines.push(Line::from(vec![
                            Span::styled("URL:  ", Style::default().fg(ACCENT)),
                            Span::raw(url.clone()),
                        ]));
                    }
                    if let Some(code) = code {
                        lines.push(Line::from(vec![
                            Span::styled("Code: ", Style::default().fg(OK_COLOR)),
                            Span::styled(
                                code.clone(),
                                Style::default().add_modifier(Modifier::BOLD),
                            ),
                        ]));
                    }
                    lines.push(Line::raw(""));
                    lines.push(Line::from(Span::styled(
                        message.clone(),
                        Style::default().fg(MUTED),
                    )));
                }
                HarnessLoginStatus::Succeeded { message } => {
                    lines.push(Line::from(Span::styled(
                        message.clone(),
                        Style::default().fg(OK_COLOR),
                    )));
                }
                HarnessLoginStatus::Failed { message } => {
                    lines.push(Line::from(Span::styled(
                        message.clone(),
                        Style::default().fg(WARN_COLOR),
                    )));
                }
            }
            (" Harness Login (Esc close) ".to_owned(), lines)
        }
        Overlay::Form {
            message,
            json_input,
            ..
        } => {
            let lines = vec![
                Line::raw(message.clone()),
                Line::raw(""),
                Line::raw("Enter JSON object answer (do not enter secrets):"),
                Line::from(Span::styled(
                    json_input.clone(),
                    Style::default().fg(USER_COLOR),
                )),
                Line::raw(""),
                Line::from(Span::styled(
                    "Enter submit | Ctrl+D decline | Esc cancel",
                    Style::default().fg(MUTED),
                )),
            ];
            (" ACP v2 Form ".to_owned(), lines)
        }
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(ACCENT))
        .title(title);
    frame.render_widget(
        Paragraph::new(lines)
            .block(block)
            .wrap(Wrap { trim: false }),
        popup,
    );
}

fn centered_rect(percent_x: u16, percent_y: u16, area: Rect) -> Rect {
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(area);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(vertical[1])[1]
}
