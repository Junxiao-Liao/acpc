use acpc_protocol::capabilities::{HarnessLoginStatus, ResearchDepth};
use acpc_protocol::local_sessions::LocalSessionSummary;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
use unicode_width::UnicodeWidthStr;

use crate::tui_app::form_state::{FormFieldKind, FormState};
use crate::tui_app::overlay_state::{BridgeOverlay, session_matches};
use crate::tui_app::state::TuiState;
use crate::tui_app::text_input::TextInput;
use crate::tui_app::theme::{
    ACCENT, ERR_COLOR, OK_COLOR, ROW_FOCUS_BG, TEXT, TEXT_FAINT, TEXT_MUTED, TEXT_STRONG,
    USER_COLOR,
};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, ScrollZone, button_span, full_row, render_dock_chrome, render_scrollbar,
    styled_field_row,
};

pub fn render_switch_dock(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    harnesses: &[String],
    selected: usize,
    scroll: usize,
    hit_map: &mut HitMap,
) {
    let desired = (harnesses.len().clamp(3, 10) + 4) as u16;
    let inner = render_dock_chrome(
        frame,
        area,
        desired,
        "Switch Harness",
        "Enter switch · Esc close",
        hit_map,
    );
    hit_map.push_scroll_zone(inner, ScrollZone::OverlayList);
    let list_y = inner.y + 1;
    let view_h = inner.height.saturating_sub(2) as usize;
    let content_w = inner.width.saturating_sub(1) as usize;
    let max_scroll = harnesses.len().saturating_sub(view_h);
    let mut start = scroll.min(max_scroll);
    if selected < start {
        start = selected;
    } else if view_h > 0 && selected >= start + view_h {
        start = (selected + 1).saturating_sub(view_h).min(max_scroll);
    }
    let mut lines = Vec::new();
    for (offset, id) in harnesses.iter().skip(start).take(view_h).enumerate() {
        let abs = start + offset;
        let active = id == &state.harness;
        lines.push(full_row(
            abs == selected,
            content_w,
            id,
            if active { "active" } else { "handoff" },
            if active { OK_COLOR } else { TEXT },
            TEXT_MUTED,
        ));
        hit_map.push_target(
            Rect::new(
                inner.x,
                list_y + offset as u16,
                inner.width.saturating_sub(1),
                1,
            ),
            HitTarget::PickerRow(abs),
        );
    }
    frame.render_widget(
        Paragraph::new(lines),
        Rect::new(
            inner.x,
            list_y,
            inner.width.saturating_sub(1),
            inner.height.saturating_sub(1),
        ),
    );
    if let Some(sb) = render_scrollbar(
        frame,
        inner,
        harnesses.len(),
        view_h,
        start,
        state.active_scrollbar_drag == Some(ScrollZone::OverlayList),
    ) {
        hit_map.push_scrollbar(ScrollZone::OverlayList, sb);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_sessions_dock(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    sessions: &[LocalSessionSummary],
    selected: usize,
    scroll: usize,
    query: &TextInput,
    hit_map: &mut HitMap,
) {
    let filtered: Vec<_> = sessions
        .iter()
        .filter(|item| session_matches(item, query.value()))
        .collect();
    let desired = (filtered.len().clamp(3, 12) + 5) as u16;
    let inner = render_dock_chrome(
        frame,
        area,
        desired,
        "Sessions",
        "Enter open · Ctrl+Enter resume · Ctrl+N new · Esc close",
        hit_map,
    );
    hit_map.push_scroll_zone(inner, ScrollZone::OverlayList);
    let search = Line::from(vec![
        Span::styled("  search: ", Style::default().fg(TEXT_MUTED)),
        Span::styled(query.value(), Style::default().fg(TEXT)),
        Span::styled("_", Style::default().fg(TEXT_MUTED)),
    ]);
    frame.render_widget(
        Paragraph::new(search),
        Rect::new(inner.x, inner.y, inner.width.saturating_sub(1), 1),
    );
    if filtered.is_empty() {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "  No matching sessions. Ctrl+N starts a new session.",
                Style::default().fg(TEXT_MUTED),
            ))),
            inner,
        );
        return;
    }
    let list_y = inner.y + 1;
    let view_h = inner.height.saturating_sub(2) as usize;
    let content_w = inner.width.saturating_sub(1) as usize;
    let max_scroll = filtered.len().saturating_sub(view_h);
    let mut start = scroll.min(max_scroll);
    if selected < start {
        start = selected;
    } else if view_h > 0 && selected >= start + view_h {
        start = (selected + 1).saturating_sub(view_h).min(max_scroll);
    }
    let mut lines = Vec::new();
    for (offset, item) in filtered.iter().skip(start).take(view_h).enumerate() {
        let abs = start + offset;
        let short = &item.id.to_string()[..8];
        let title = item
            .title
            .as_deref()
            .filter(|text| !text.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("#{short}"));
        let harness = item.harness.as_deref().unwrap_or("unknown");
        lines.push(full_row(
            abs == selected,
            content_w,
            &title,
            &format!("{harness} · {}", item.cwd),
            TEXT,
            TEXT_MUTED,
        ));
        hit_map.push_target(
            Rect::new(
                inner.x,
                list_y + offset as u16,
                inner.width.saturating_sub(1),
                1,
            ),
            HitTarget::PickerRow(abs),
        );
    }
    frame.render_widget(
        Paragraph::new(lines),
        Rect::new(
            inner.x,
            list_y,
            inner.width.saturating_sub(1),
            inner.height.saturating_sub(1),
        ),
    );
    if let Some(sb) = render_scrollbar(
        frame,
        inner,
        filtered.len(),
        view_h,
        start,
        state.active_scrollbar_drag == Some(ScrollZone::OverlayList),
    ) {
        hit_map.push_scrollbar(ScrollZone::OverlayList, sb);
    }
}

pub fn render_first_run_dock(
    frame: &mut Frame<'_>,
    area: Rect,
    selected: usize,
    hit_map: &mut HitMap,
) {
    let inner = render_dock_chrome(
        frame,
        area,
        9,
        "Quick Start",
        "Enter choose · c command · r registry · a advanced",
        hit_map,
    );
    let rows = [
        (
            "Harness command",
            "Enter an explicit command such as `agent --acp`",
        ),
        (
            "ACP Registry",
            "Choose a catalog agent; sync remains explicit",
        ),
        (
            "Advanced setup",
            "Open the full harness, tier, and model setup",
        ),
    ];
    for (index, (title, detail)) in rows.iter().enumerate() {
        let row = full_row(
            index == selected,
            inner.width.saturating_sub(1) as usize,
            title,
            detail,
            TEXT,
            TEXT_MUTED,
        );
        frame.render_widget(
            Paragraph::new(row),
            Rect::new(
                inner.x,
                inner.y + index as u16,
                inner.width.saturating_sub(1),
                1,
            ),
        );
        hit_map.push_target(
            Rect::new(
                inner.x,
                inner.y + index as u16,
                inner.width.saturating_sub(1),
                1,
            ),
            HitTarget::PickerRow(index),
        );
    }
}

pub fn render_research_dock(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    depth: ResearchDepth,
    topic: &TextInput,
    hit_map: &mut HitMap,
) {
    let inner = render_dock_chrome(
        frame,
        area,
        8,
        "Research Run",
        "Tab depth · Enter run · Esc close",
        hit_map,
    );
    let w = inner.width as usize;
    hit_map.push_target(
        Rect::new(inner.x, inner.y, inner.width, 1),
        HitTarget::ResearchDepth,
    );
    hit_map.push_target(
        Rect::new(inner.x, inner.y + 1, inner.width, 1),
        HitTarget::ResearchTopic,
    );
    let lines = vec![
        styled_field_row(
            false,
            w,
            "Depth",
            14,
            vec![Span::styled(
                format!("‹ {} ›", depth.as_str()),
                Style::default().fg(OK_COLOR).add_modifier(Modifier::BOLD),
            )],
            "Tab / click cycle",
        ),
        styled_field_row(
            true,
            w,
            "Topic",
            14,
            topic.render_spans(
                true,
                "what should the agent research?",
                false,
                w.saturating_sub(20),
                ROW_FOCUS_BG,
            ),
            "",
        ),
        Line::raw(""),
        Line::from(Span::styled(
            if state.controls.supports_research {
                "  Press Enter to launch /research."
            } else {
                "  Active harness does not advertise /research; submitting sends a structured prompt."
            },
            Style::default().fg(TEXT_MUTED),
        )),
    ];
    frame.render_widget(Paragraph::new(lines), inner);
}

pub fn render_login_dock(
    frame: &mut Frame<'_>,
    area: Rect,
    harness: &str,
    status: &HarnessLoginStatus,
    hit_map: &mut HitMap,
) {
    let inner = render_dock_chrome(
        frame,
        area,
        9,
        &format!("Harness Login · {harness}"),
        "Esc close",
        hit_map,
    );
    let mut lines = Vec::new();
    match status {
        HarnessLoginStatus::Pending => lines.push(Line::raw("  Starting login flow...")),
        HarnessLoginStatus::AwaitingUser { url, code, message } => {
            if let Some(url) = url {
                lines.push(Line::from(vec![
                    Span::styled("  URL:   ", Style::default().fg(ACCENT)),
                    Span::styled(url.clone(), Style::default().fg(TEXT_STRONG)),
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
                format!("  ✓ {message}"),
                Style::default().fg(OK_COLOR),
            )));
        }
        HarnessLoginStatus::Failed { message } => {
            lines.push(Line::from(Span::styled(
                format!("  ✗ {message}"),
                Style::default().fg(ERR_COLOR),
            )));
        }
    }
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

pub fn render_bridge_dock(
    frame: &mut Frame<'_>,
    area: Rect,
    ov: &BridgeOverlay,
    hit_map: &mut HitMap,
) {
    let inner = render_dock_chrome(
        frame,
        area,
        9,
        "Remote-Control Bridge",
        "Tab move · Enter submit · Esc close",
        hit_map,
    );
    let w = inner.width as usize;
    let field_w = w.saturating_sub(20).max(12);
    let mut lines = vec![Line::from(vec![
        Span::styled("  Status: ", Style::default().fg(TEXT_MUTED)),
        Span::styled(
            if ov.connected {
                "Connected"
            } else {
                "Disconnected"
            },
            Style::default().fg(if ov.connected { OK_COLOR } else { TEXT_FAINT }),
        ),
    ])];
    let bg0 = if ov.focused == 0 {
        ROW_FOCUS_BG
    } else {
        Color::Reset
    };
    lines.push(styled_field_row(
        ov.focused == 0,
        w,
        "Host URL",
        14,
        ov.origin.render_spans(
            ov.focused == 0,
            "https://acpc.example.com",
            false,
            field_w,
            bg0,
        ),
        "",
    ));
    hit_map.push_target(
        Rect::new(inner.x, inner.y + 1, inner.width, 1),
        HitTarget::BridgeField(0),
    );

    let bg1 = if ov.focused == 1 {
        ROW_FOCUS_BG
    } else {
        Color::Reset
    };
    lines.push(styled_field_row(
        ov.focused == 1,
        w,
        "JWT Token",
        14,
        ov.token
            .render_spans(ov.focused == 1, "paste bearer JWT", true, field_w, bg1),
        "",
    ));
    hit_map.push_target(
        Rect::new(inner.x, inner.y + 2, inner.width, 1),
        HitTarget::BridgeField(1),
    );
    lines.push(Line::raw(""));
    let label = if ov.connected {
        "Disconnect Bridge"
    } else {
        "Connect Bridge"
    };
    let btn = button_span(label, ov.focused == 2, ACCENT);
    let bw = btn.content.as_ref().width() as u16;
    hit_map.push_target(
        Rect::new(inner.x + 2, inner.y + 4, bw, 1),
        HitTarget::BridgeSubmit,
    );
    lines.push(Line::from(vec![Span::raw("  "), btn]));
    if !ov.error.is_empty() {
        lines.push(Line::from(Span::styled(
            format!("  ✗ {}", ov.error),
            Style::default().fg(ERR_COLOR),
        )));
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

pub fn render_form_dock(frame: &mut Frame<'_>, area: Rect, form: &FormState, hit_map: &mut HitMap) {
    let desired = (form.fields.len().clamp(3, 10) + 6) as u16;
    let inner = render_dock_chrome(
        frame,
        area,
        desired,
        "ACP v2 Structured Form",
        "Enter submit · Ctrl+D decline · Esc cancel",
        hit_map,
    );
    let w = inner.width as usize;
    let mut lines = vec![
        Line::from(Span::styled(
            format!("  {}", form.message),
            Style::default()
                .fg(TEXT_STRONG)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            "  Do not enter credentials, tokens, or secrets.",
            Style::default().fg(TEXT_FAINT),
        )),
        Line::raw(""),
    ];
    if form.use_raw_json {
        lines.push(Line::from(Span::styled(
            format!("  {}▌", form.raw_json),
            Style::default().fg(USER_COLOR),
        )));
    } else {
        for (idx, field) in form.fields.iter().enumerate() {
            let active = idx == form.selected;
            let bg = if active { ROW_FOCUS_BG } else { Color::Reset };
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
                    format!("‹ {choice} ›")
                }
            };
            let row_y = inner.y + 3 + idx as u16;
            hit_map.push_target(
                Rect::new(inner.x, row_y, inner.width, 1),
                HitTarget::FormField(idx),
            );
            lines.push(styled_field_row(
                active,
                w,
                &format!("{}{req}", field.label),
                18,
                vec![Span::styled(val, Style::default().fg(USER_COLOR).bg(bg))],
                "",
            ));
        }
    }
    frame.render_widget(Paragraph::new(lines), inner);
}
