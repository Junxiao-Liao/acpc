use acpc_protocol::capabilities::HarnessLoginStatus;
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};

use crate::tui_app::form_state::{FormFieldKind, FormState};
use crate::tui_app::fusion_overlay::render_fusion;
use crate::tui_app::harnesses_overlay::render_harnesses;
use crate::tui_app::overlay_state::{BridgeOverlay, Overlay};
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    ACCENT, ERR_COLOR, OK_COLOR, ROW_FOCUS_BG, TEXT, TEXT_FAINT, TEXT_MUTED, USER_COLOR, WARN_COLOR,
};

pub fn render_overlay(frame: &mut Frame<'_>, area: Rect, state: &TuiState, overlay: &Overlay) {
    let (px, py) = match overlay {
        Overlay::Fusion(_) | Overlay::Harnesses(_) | Overlay::Help => (80, 78),
        _ => (74, 68),
    };
    let popup = centered_rect(px, py, area);
    frame.render_widget(Clear, popup);

    let (title, lines) = match overlay {
        Overlay::Help => render_help(),
        Overlay::Harnesses(ov) => render_harnesses(ov),
        Overlay::Fusion(ov) => render_fusion(ov, state),
        Overlay::ModelSearch {
            query, selected, ..
        } => render_model_search(state, query, *selected),
        Overlay::SwitchHarness {
            harnesses,
            selected,
        } => render_switch_harness(state, harnesses, *selected),
        Overlay::Sessions { sessions, selected } => render_sessions(sessions, *selected),
        Overlay::Research { depth, topic } => render_research(state, *depth, topic),
        Overlay::Login { harness, status } => render_login(harness, status),
        Overlay::Bridge(ov) => render_bridge(ov),
        Overlay::Form(form) => render_form(form),
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(ACCENT))
        .title(Span::styled(
            title,
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ));
    frame.render_widget(
        Paragraph::new(lines)
            .block(block)
            .wrap(Wrap { trim: false }),
        popup,
    );
}

fn render_help() -> (String, Vec<Line<'static>>) {
    (
        " Help · Commands & Keys (Esc close) ".to_owned(),
        vec![
            section("Slash Commands"),
            kv(
                "/model  /fusion  /tier",
                "Configure model and 1/2/3-tier Fusion (Lead / Middle / Worker)",
            ),
            kv(
                "/harnesses  /config",
                "Sync ACP Registry, test handshake, or manage local harnesses",
            ),
            kv(
                "/switch [harness]",
                "Switch active harness mid-session with Semantic Handoff",
            ),
            kv(
                "/resume  /sessions",
                "Browse and resume any previous local session",
            ),
            kv(
                "/new  /clear",
                "Start a fresh session in the current workspace",
            ),
            kv(
                "/research [depth] [topic]",
                "Launch structured /research with depth selection",
            ),
            kv(
                "/login",
                "Run the configured login flow for the active harness",
            ),
            kv("/workers", "Toggle the live worker activity drawer"),
            kv(
                "/bridge",
                "Connect or disconnect remote-control bridge to host-server",
            ),
            kv("/cancel", "Cancel the active turn"),
            kv("/quit  /exit", "Exit acpc cleanly"),
            Line::raw(""),
            section("Keybindings"),
            kv("Enter / Shift+Enter", "Send prompt / Insert newline"),
            kv("Ctrl+P", "Open /fusion & /model configurator"),
            kv("Ctrl+O", "Open /harnesses setup & manager"),
            kv("Ctrl+K", "Quick search-on-input model picker"),
            kv("Ctrl+R", "Open /resume sessions picker"),
            kv("Ctrl+W", "Toggle workers drawer"),
            kv("Esc", "Close modal or cancel running turn"),
            kv(
                "Ctrl+C",
                "Cancel turn -> clear composer -> double-press quits",
            ),
            kv("PgUp / PgDn / End", "Scroll transcript / jump to bottom"),
        ],
    )
}

fn render_model_search(
    state: &TuiState,
    query: &str,
    selected: usize,
) -> (String, Vec<Line<'static>>) {
    let result = state.controls.search_models(query);
    let mut lines = vec![
        Line::from(vec![
            Span::styled("  Search: ", Style::default().fg(ACCENT)),
            Span::styled(format!("{query}▌"), Style::default().fg(USER_COLOR)),
        ]),
        Line::raw(""),
    ];
    if let Some(guidance) = result.guidance {
        lines.push(Line::from(Span::styled(
            format!("  {guidance}"),
            Style::default().fg(TEXT_MUTED),
        )));
        lines.push(Line::from(Span::styled(
            format!(
                "  {} model(s) advertised by '{}'.",
                result.total_available, state.harness
            ),
            Style::default().fg(TEXT_FAINT),
        )));
    } else if result.matches.is_empty() {
        lines.push(Line::from(Span::styled(
            "  No matching models.",
            Style::default().fg(WARN_COLOR),
        )));
    } else {
        for (idx, model) in result.matches.iter().take(12).enumerate() {
            lines.push(selectable_row(
                idx == selected,
                model.name.clone(),
                model.id.clone(),
                TEXT,
            ));
        }
    }
    (
        " Choose Model on Search (Enter select · Esc close) ".to_owned(),
        lines,
    )
}

fn render_switch_harness(
    state: &TuiState,
    harnesses: &[String],
    selected: usize,
) -> (String, Vec<Line<'static>>) {
    let mut lines = vec![
        Line::from(Span::styled(
            "  Switch active harness using Semantic Handoff:",
            Style::default().fg(TEXT_MUTED),
        )),
        Line::raw(""),
    ];
    for (idx, id) in harnesses.iter().enumerate() {
        let badge = if id == &state.harness {
            "active"
        } else {
            "handoff"
        };
        lines.push(selectable_row(
            idx == selected,
            id.clone(),
            badge.to_owned(),
            if id == &state.harness { OK_COLOR } else { TEXT },
        ));
    }
    (
        " Switch Harness (Enter switch · Esc close) ".to_owned(),
        lines,
    )
}

fn render_sessions(
    sessions: &[acpc_protocol::local_sessions::LocalSessionSummary],
    selected: usize,
) -> (String, Vec<Line<'static>>) {
    let mut lines = vec![Line::raw("")];
    if sessions.is_empty() {
        lines.push(Line::from(Span::styled(
            "  No saved local sessions yet.",
            Style::default().fg(TEXT_MUTED),
        )));
    } else {
        let visible = 14usize;
        let start = selected.saturating_sub(visible.saturating_sub(1));
        for (offset, item) in sessions.iter().skip(start).take(visible).enumerate() {
            let short = &item.id.to_string()[..8];
            lines.push(selectable_row(
                start + offset == selected,
                format!("#{short}"),
                item.cwd.clone(),
                TEXT,
            ));
        }
    }
    (
        " Resume Local Session (Enter resume · n new session · Esc close) ".to_owned(),
        lines,
    )
}

fn render_research(
    state: &TuiState,
    depth: acpc_protocol::capabilities::ResearchDepth,
    topic: &str,
) -> (String, Vec<Line<'static>>) {
    let lines = vec![
        Line::raw(""),
        Line::from(vec![
            Span::styled("  Depth (Tab cycle): ", Style::default().fg(ACCENT)),
            Span::styled(
                depth.as_str().to_owned(),
                Style::default().fg(OK_COLOR).add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::raw(""),
        Line::from(vec![
            Span::styled("  Topic: ", Style::default().fg(ACCENT)),
            Span::styled(format!("{topic}▌"), Style::default().fg(USER_COLOR)),
        ]),
        Line::raw(""),
        Line::from(Span::styled(
            if state.controls.supports_research {
                "  Press Enter to run /research."
            } else {
                "  Current harness does not advertise /research; submitting sends plain prompt."
            },
            Style::default().fg(TEXT_MUTED),
        )),
    ];
    (
        " Research Run (Tab depth · Enter run · Esc close) ".to_owned(),
        lines,
    )
}

fn render_login(harness: &str, status: &HarnessLoginStatus) -> (String, Vec<Line<'static>>) {
    let mut lines = vec![
        Line::raw(""),
        Line::from(vec![
            Span::styled("  Harness: ", Style::default().fg(TEXT_MUTED)),
            Span::styled(
                harness.to_owned(),
                Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::raw(""),
    ];
    match status {
        HarnessLoginStatus::Pending => lines.push(Line::raw("  Starting login flow...")),
        HarnessLoginStatus::AwaitingUser { url, code, message } => {
            if let Some(url) = url {
                lines.push(Line::from(vec![
                    Span::styled("  URL:   ", Style::default().fg(ACCENT)),
                    Span::raw(url.clone()),
                ]));
            }
            if let Some(code) = code {
                lines.push(Line::from(vec![
                    Span::styled("  Code:  ", Style::default().fg(OK_COLOR)),
                    Span::styled(code.clone(), Style::default().add_modifier(Modifier::BOLD)),
                ]));
            }
            lines.push(Line::raw(""));
            lines.push(Line::from(Span::styled(
                format!("  {message}"),
                Style::default().fg(TEXT_MUTED),
            )));
        }
        HarnessLoginStatus::Succeeded { message } => {
            lines.push(Line::from(Span::styled(
                format!("  {message}"),
                Style::default().fg(OK_COLOR),
            )));
        }
        HarnessLoginStatus::Failed { message } => {
            lines.push(Line::from(Span::styled(
                format!("  {message}"),
                Style::default().fg(ERR_COLOR),
            )));
        }
    }
    (" Harness Login (Esc close) ".to_owned(), lines)
}

fn render_bridge(ov: &BridgeOverlay) -> (String, Vec<Line<'static>>) {
    let mut lines = vec![
        Line::raw(""),
        Line::from(vec![
            Span::styled("  Status: ", Style::default().fg(TEXT_MUTED)),
            Span::styled(
                if ov.connected {
                    "Connected"
                } else {
                    "Disconnected"
                },
                Style::default().fg(if ov.connected { OK_COLOR } else { TEXT_FAINT }),
            ),
        ]),
        Line::raw(""),
    ];
    let masked_token = if ov.token.is_empty() {
        "(empty)".to_owned()
    } else {
        "•".repeat(ov.token.len().min(24))
    };
    for (idx, (label, val)) in [("Host URL", ov.origin.clone()), ("JWT Token", masked_token)]
        .iter()
        .enumerate()
    {
        let active = ov.focused == idx;
        let bg = if active { ROW_FOCUS_BG } else { Color::Reset };
        let marker = if active { "› " } else { "  " };
        lines.push(Line::from(vec![
            Span::styled(marker, Style::default().fg(ACCENT).bg(bg)),
            Span::styled(
                format!("{label:<12}"),
                Style::default().fg(TEXT_MUTED).bg(bg),
            ),
            Span::styled(val.clone(), Style::default().fg(USER_COLOR).bg(bg)),
        ]));
    }
    lines.push(Line::raw(""));
    let action_label = if ov.connected {
        " [ Disconnect Bridge ] "
    } else {
        " [ Connect Bridge ] "
    };
    lines.push(Line::from(vec![
        Span::raw("  "),
        Span::styled(
            action_label,
            if ov.focused == 2 {
                Style::default()
                    .fg(Color::Black)
                    .bg(ACCENT)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(ACCENT)
            },
        ),
    ]));
    if !ov.error.is_empty() {
        lines.push(Line::raw(""));
        lines.push(Line::from(Span::styled(
            format!("  {}", ov.error),
            Style::default().fg(ERR_COLOR),
        )));
    }
    (
        " Remote-Control Bridge (Tab move · Enter submit · Esc close) ".to_owned(),
        lines,
    )
}

fn render_form(form: &FormState) -> (String, Vec<Line<'static>>) {
    let mut lines = vec![
        Line::raw(""),
        Line::from(Span::styled(
            format!("  {}", form.message),
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            "  Do not enter credentials, tokens, or secrets.",
            Style::default().fg(TEXT_FAINT),
        )),
        Line::raw(""),
    ];
    if form.use_raw_json {
        lines.push(Line::from(Span::styled(
            "  JSON object answer:",
            Style::default().fg(TEXT_MUTED),
        )));
        lines.push(Line::from(Span::styled(
            format!("  {}▌", form.raw_json),
            Style::default().fg(USER_COLOR),
        )));
    } else {
        for (idx, field) in form.fields.iter().enumerate() {
            let active = idx == form.selected;
            let bg = if active { ROW_FOCUS_BG } else { Color::Reset };
            let marker = if active { "› " } else { "  " };
            let req = if field.required { "*" } else { "" };
            let val = match &field.kind {
                FormFieldKind::Text(v) => {
                    if v.is_empty() {
                        "(empty)".to_owned()
                    } else {
                        v.clone()
                    }
                }
                FormFieldKind::Number { text, .. } => {
                    if text.is_empty() {
                        "(number)".to_owned()
                    } else {
                        text.clone()
                    }
                }
                FormFieldKind::Boolean(b) => {
                    if *b {
                        "[x] true".to_owned()
                    } else {
                        "[ ] false".to_owned()
                    }
                }
                FormFieldKind::Enum { options, selected } => {
                    let choice = options.get(*selected).map(String::as_str).unwrap_or("");
                    format!("◀ {choice} ▶")
                }
            };
            lines.push(Line::from(vec![
                Span::styled(marker, Style::default().fg(ACCENT).bg(bg)),
                Span::styled(
                    format!("{}{req:<2} ", field.label),
                    Style::default().fg(TEXT_MUTED).bg(bg),
                ),
                Span::styled(val, Style::default().fg(USER_COLOR).bg(bg)),
            ]));
        }
    }
    lines.push(Line::raw(""));
    lines.push(Line::from(Span::styled(
        "  ↑↓/Tab field · ←→/Space toggle · Enter submit · Ctrl+D decline · Esc cancel",
        Style::default().fg(TEXT_FAINT),
    )));
    (" ACP v2 Form ".to_owned(), lines)
}

pub fn section(title: &str) -> Line<'static> {
    Line::from(Span::styled(
        format!("  {title}"),
        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
    ))
}

fn kv(key: &str, desc: &str) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!("  {key:<26}"), Style::default().fg(TEXT)),
        Span::styled(desc.to_owned(), Style::default().fg(TEXT_MUTED)),
    ])
}

pub fn selectable_row(
    selected: bool,
    left: String,
    right: String,
    left_color: Color,
) -> Line<'static> {
    let bg = if selected { ROW_FOCUS_BG } else { Color::Reset };
    let marker = if selected { "› " } else { "  " };
    Line::from(vec![
        Span::styled(marker, Style::default().fg(ACCENT).bg(bg)),
        Span::styled(
            format!("{left:<30} "),
            Style::default()
                .fg(left_color)
                .bg(bg)
                .add_modifier(if selected {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                }),
        ),
        Span::styled(right, Style::default().fg(TEXT_MUTED).bg(bg)),
    ])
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
