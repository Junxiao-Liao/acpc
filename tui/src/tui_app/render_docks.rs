use acpc_protocol::capabilities::{HarnessLoginStatus, ResearchDepth, SessionConfigChoice};
use acpc_protocol::local_sessions::LocalSessionSummary;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
use unicode_width::UnicodeWidthStr;

use crate::tui_app::overlay_state::{BridgeOverlay, session_matches};
use crate::tui_app::state::TuiState;
use crate::tui_app::text_input::TextInput;
use crate::tui_app::theme::{
    accent_color, accent_style, err_style, ok_color, ok_style, row_focus_bg, surface_bg,
    text_color, text_faint_color, text_muted_color, text_muted_style, text_strong_style,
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
    let desired = (harnesses.len().clamp(3, 10) + 2) as u16;
    let inner = render_dock_chrome(
        frame,
        area,
        desired,
        "Switch Harness",
        "Enter switch · Esc close",
        hit_map,
    );
    hit_map.push_scroll_zone(inner, ScrollZone::OverlayList);
    let list_y = inner.y;
    let view_h = inner.height as usize;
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
            if active { ok_color() } else { text_color() },
            text_muted_color(),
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
        Rect::new(inner.x, list_y, inner.width.saturating_sub(1), inner.height),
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
pub fn render_mode_picker_dock(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    modes: &[SessionConfigChoice],
    native: bool,
    selected: usize,
    scroll: usize,
    hit_map: &mut HitMap,
) {
    let desired = (modes.len().clamp(3, 10) + 2) as u16;
    let title = if native {
        "Execution Mode · Native ACP"
    } else {
        "Execution Mode · Client Policy"
    };
    let inner = render_dock_chrome(
        frame,
        area,
        desired,
        title,
        "Enter select · Shift+Tab cycle · Esc close",
        hit_map,
    );
    hit_map.push_scroll_zone(inner, ScrollZone::OverlayList);
    let view_h = inner.height as usize;
    let content_w = inner.width.saturating_sub(1) as usize;
    let max_scroll = modes.len().saturating_sub(view_h);
    let mut start = scroll.min(max_scroll);
    if selected < start {
        start = selected;
    } else if view_h > 0 && selected >= start + view_h {
        start = (selected + 1).saturating_sub(view_h).min(max_scroll);
    }
    let current = crate::tui_app::preference_actions::effective_mode_id(state);
    let mut lines = Vec::new();
    for (offset, choice) in modes.iter().skip(start).take(view_h).enumerate() {
        let abs = start + offset;
        let active = choice.value.eq_ignore_ascii_case(&current);
        let left = if active {
            format!("★ {}", choice.name)
        } else {
            choice.name.clone()
        };
        let right = choice
            .description
            .as_deref()
            .filter(|desc| !desc.is_empty())
            .map(|desc| format!("{} · {desc}", choice.value))
            .unwrap_or_else(|| choice.value.clone());
        lines.push(full_row(
            abs == selected,
            content_w,
            &left,
            &right,
            if active { ok_color() } else { text_color() },
            text_muted_color(),
        ));
        hit_map.push_target(
            Rect::new(
                inner.x,
                inner.y + offset as u16,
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
            inner.y,
            inner.width.saturating_sub(1),
            inner.height,
        ),
    );
    if let Some(sb) = render_scrollbar(
        frame,
        inner,
        modes.len(),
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
    let desired = (sessions.len().clamp(3, 12) + 3) as u16;
    let inner = render_dock_chrome(
        frame,
        area,
        desired,
        "Sessions",
        "Enter resume · Ctrl+O history · Ctrl+N new · Esc close",
        hit_map,
    );
    hit_map.push_scroll_zone(inner, ScrollZone::OverlayList);
    let mut search_spans = vec![Span::styled("  search: ", text_muted_style())];
    search_spans.extend(query.render_spans(
        true,
        "type to filter sessions...",
        false,
        inner.width.saturating_sub(14) as usize,
        row_focus_bg(),
    ));
    let search_area = Rect::new(inner.x, inner.y, inner.width.saturating_sub(1), 1);
    hit_map.push_target(search_area, HitTarget::PickerSearchInput);
    frame.render_widget(Paragraph::new(Line::from(search_spans)), search_area);
    let cursor_x = inner.x.saturating_add(
        10 + query.cursor_visual_col(inner.width.saturating_sub(14) as usize) as u16,
    );
    if cursor_x < inner.x.saturating_add(inner.width) {
        frame.set_cursor_position((cursor_x, inner.y));
    }
    if filtered.is_empty() {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "  No matching sessions. Ctrl+N starts a new session.",
                text_muted_style(),
            ))),
            Rect::new(
                inner.x,
                inner.y + 1,
                inner.width.saturating_sub(1),
                inner.height.saturating_sub(1),
            ),
        );
        return;
    }
    let list_y = inner.y + 1;
    let view_h = inner.height.saturating_sub(1) as usize;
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
            text_color(),
            text_muted_color(),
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
        Rect::new(inner.x, list_y, inner.width, inner.height.saturating_sub(1)),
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
        "Enter choose · c/r/a paths · Esc close",
        hit_map,
    );
    let rows = [
        (
            "Harness command",
            "— Recommended when you know the binary or runner command",
        ),
        ("ACP Registry", "— Browse the catalog and install a harness"),
        ("Advanced setup", "— Full harness, tier, and model setup"),
    ];
    for (index, (title, detail)) in rows.iter().enumerate() {
        let row = full_row(
            index == selected,
            inner.width.saturating_sub(1) as usize,
            title,
            detail,
            text_color(),
            text_muted_color(),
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
    focused: usize,
    hit_map: &mut HitMap,
) {
    let inner = render_dock_chrome(
        frame,
        area,
        8,
        "Research Run",
        "↑↓ fields · ←→ depth · Enter run · Esc close",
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
            focused == 0,
            w,
            "Depth",
            14,
            vec![Span::styled(
                format!("‹ {} ›", depth.as_str()),
                ok_style().add_modifier(Modifier::BOLD),
            )],
            "←→ cycle · Enter edit topic",
        ),
        styled_field_row(
            focused == 1,
            w,
            "Topic",
            14,
            topic.render_spans(
                focused == 1,
                "what should the agent research?",
                false,
                w.saturating_sub(20),
                row_focus_bg(),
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
            text_muted_style(),
        )),
    ];
    frame.render_widget(Paragraph::new(lines), inner);
    let cursor_x = inner
        .x
        .saturating_add(16 + topic.cursor_visual_col(w.saturating_sub(20)) as u16);
    if focused == 1 && cursor_x < inner.x.saturating_add(inner.width) {
        frame.set_cursor_position((cursor_x, inner.y + 1));
    }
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
                    Span::styled("  URL:   ", accent_style()),
                    Span::styled(url.clone(), text_strong_style()),
                ]));
            }
            if let Some(code) = code {
                lines.push(Line::from(vec![
                    Span::styled("  Code:  ", ok_style()),
                    Span::styled(code.clone(), Style::default().add_modifier(Modifier::BOLD)),
                ]));
            }
            lines.push(Line::raw(""));
            lines.push(Line::from(Span::styled(
                format!("  {message}"),
                text_muted_style(),
            )));
        }
        HarnessLoginStatus::Succeeded { message } => {
            lines.push(Line::from(Span::styled(
                format!("  ✓ {message}"),
                ok_style(),
            )));
        }
        HarnessLoginStatus::Failed { message } => {
            lines.push(Line::from(Span::styled(
                format!("  × {message}"),
                err_style(),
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
        Span::styled("  Status: ", text_muted_style()),
        Span::styled(
            if ov.connected {
                "Connected"
            } else {
                "Disconnected"
            },
            Style::default().fg(if ov.connected {
                ok_color()
            } else {
                text_faint_color()
            }),
        ),
    ])];
    let bg0 = if ov.focused == 0 {
        row_focus_bg()
    } else {
        surface_bg()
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
        row_focus_bg()
    } else {
        surface_bg()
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
    let btn = button_span(label, ov.focused == 2, accent_color());
    let bw = btn.content.as_ref().width() as u16;
    hit_map.push_target(
        Rect::new(inner.x + 2, inner.y + 4, bw, 1),
        HitTarget::BridgeSubmit,
    );
    lines.push(Line::from(vec![Span::raw("  "), btn]));
    if !ov.error.is_empty() {
        lines.push(Line::from(Span::styled(
            format!("  × {}", ov.error),
            err_style(),
        )));
    }
    frame.render_widget(Paragraph::new(lines), inner);
    let (input, row) = if ov.focused == 0 {
        (&ov.origin, 1)
    } else {
        (&ov.token, 2)
    };
    let cursor_x = inner
        .x
        .saturating_add(16 + input.cursor_visual_col(field_w) as u16);
    if ov.focused <= 1 && cursor_x < inner.x.saturating_add(inner.width) {
        frame.set_cursor_position((cursor_x, inner.y + row));
    }
}
