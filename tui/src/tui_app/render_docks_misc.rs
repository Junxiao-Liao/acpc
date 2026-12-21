use acpc_protocol::capabilities::HarnessLoginStatus;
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
    warn_color,
};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, ScrollZone, button_span, full_row, render_dock_chrome, render_scrollbar,
    styled_field_row,
};

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_sessions_dock(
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
    let desired = ((filtered.len() + 1).clamp(3, 12) + 3) as u16;
    let inner = render_dock_chrome(
        frame,
        area,
        desired,
        "Sessions",
        "Enter resume · Esc close",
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
    let list_y = inner.y + 1;
    let view_h = inner.height.saturating_sub(1) as usize;
    let content_w = inner.width.saturating_sub(1) as usize;
    let row_count = filtered.len() + 1;
    let max_scroll = row_count.saturating_sub(view_h);
    let mut start = scroll.min(max_scroll);
    if selected < start {
        start = selected;
    } else if view_h > 0 && selected >= start + view_h {
        start = (selected + 1).saturating_sub(view_h).min(max_scroll);
    }
    let mut lines = Vec::new();
    for row in start..row_count.min(start + view_h) {
        let offset = row - start;
        if row == 0 {
            lines.push(full_row(
                selected == 0,
                content_w,
                "+ New session",
                "",
                accent_color(),
                text_muted_color(),
            ));
        } else if let Some(item) = filtered.get(row - 1) {
            let short = &item.id.to_string()[..8];
            let title = item
                .title
                .as_deref()
                .filter(|text| !text.trim().is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("#{short}"));
            let harness = item.harness.as_deref().unwrap_or("unknown");
            lines.push(full_row(
                row == selected,
                content_w,
                &title,
                &format!("{harness} · {}", item.cwd),
                text_color(),
                text_muted_color(),
            ));
        }
        hit_map.push_target(
            Rect::new(
                inner.x,
                list_y + offset as u16,
                inner.width.saturating_sub(1),
                1,
            ),
            HitTarget::PickerRow(row),
        );
    }
    if filtered.is_empty() {
        lines.push(Line::from(Span::styled(
            "  No matching sessions.",
            text_muted_style(),
        )));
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
        row_count,
        view_h,
        start,
        state.active_scrollbar_drag == Some(ScrollZone::OverlayList),
    ) {
        hit_map.push_scrollbar(ScrollZone::OverlayList, sb);
    }
}

pub(crate) fn render_first_run_dock(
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

pub(crate) fn render_login_dock(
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

pub(crate) fn render_bridge_dock(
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
            } else if ov.enabled {
                "Enabled"
            } else {
                "Disabled"
            },
            Style::default().fg(if ov.connected {
                ok_color()
            } else if ov.enabled {
                warn_color()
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
        ov.token.render_spans(
            ov.focused == 1,
            if ov.has_saved_token {
                "saved token kept when unchanged"
            } else {
                "paste bearer JWT"
            },
            true,
            field_w,
            bg1,
        ),
        "",
    ));
    hit_map.push_target(
        Rect::new(inner.x, inner.y + 2, inner.width, 1),
        HitTarget::BridgeField(1),
    );
    lines.push(Line::raw(""));
    let btn = button_span(ov.primary_label(), ov.focused == 2, accent_color());
    let bw = btn.content.as_ref().width() as u16;
    hit_map.push_target(
        Rect::new(inner.x + 2, inner.y + 4, bw, 1),
        HitTarget::BridgeSubmit,
    );
    let mut button_row = vec![Span::raw("  "), btn];
    if ov.slot_count() > 3 {
        let secondary = button_span(ov.secondary_label(), ov.focused == 3, warn_color());
        let sw = secondary.content.as_ref().width() as u16;
        hit_map.push_target(
            Rect::new(inner.x + 4 + bw, inner.y + 4, sw, 1),
            HitTarget::BridgeSecondary,
        );
        button_row.push(Span::raw("  "));
        button_row.push(secondary);
    }
    lines.push(Line::from(button_row));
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
