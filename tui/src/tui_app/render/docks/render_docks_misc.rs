use acpc_protocol::local_sessions::LocalSessionSummary;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use rust_i18n::t;

use crate::strings::{bridge, overlays};
use crate::tui_app::overlay_state::{BridgeOverlay, session_matches};
use crate::tui_app::state::TuiState;
use crate::tui_app::text_input::TextInput;
use crate::tui_app::theme::{
    accent_color, err_style, ok_color, row_focus_bg, surface_bg, text_color, text_faint_color,
    text_muted_color, text_muted_style, warn_color,
};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, ScrollZone, button_span, full_row, render_dock_chrome, render_scrollbar,
    styled_field_row,
};

pub(crate) struct SessionsDockView<'a> {
    pub selected: usize,
    pub scroll: usize,
    pub query: &'a TextInput,
}

pub(crate) fn render_sessions_dock(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    sessions: &[LocalSessionSummary],
    view: SessionsDockView<'_>,
    hit_map: &mut HitMap,
) {
    let SessionsDockView {
        selected,
        scroll,
        query,
    } = view;
    let filtered: Vec<_> = sessions
        .iter()
        .filter(|item| session_matches(item, query.value()))
        .collect();
    let desired = ((filtered.len() + 1).clamp(3, 12) + 3) as u16;
    let inner = render_dock_chrome(
        frame,
        area,
        desired,
        t!(overlays::SESSIONS_TITLE).as_ref(),
        t!(overlays::SESSIONS_HINT).as_ref(),
        hit_map,
    );
    hit_map.push_scroll_zone(inner, ScrollZone::OverlayList);
    let mut search_spans = vec![Span::styled(
        t!(overlays::SESSIONS_SEARCH_LABEL),
        text_muted_style(),
    )];
    search_spans.extend(query.render_spans(
        true,
        t!(overlays::SESSIONS_SEARCH_PLACEHOLDER).as_ref(),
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
                t!(overlays::NEW_SESSION).as_ref(),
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
            let unknown_harness = t!(overlays::UNKNOWN_HARNESS);
            let harness = item.harness.as_deref().unwrap_or(unknown_harness.as_ref());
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
            t!(overlays::NO_MATCHING_SESSIONS),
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
        state.viewport.active_scrollbar_drag == Some(ScrollZone::OverlayList),
    ) {
        hit_map.push_scrollbar(ScrollZone::OverlayList, sb);
    }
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
        t!(bridge::DOCK_TITLE).as_ref(),
        t!(bridge::DOCK_HINT).as_ref(),
        hit_map,
    );
    let w = inner.width as usize;
    let field_w = w.saturating_sub(20).max(12);
    let mut lines = vec![Line::from(vec![
        Span::styled(t!(bridge::STATUS_LABEL), text_muted_style()),
        Span::styled(
            if ov.connected {
                t!(bridge::STATE_CONNECTED)
            } else if ov.enabled {
                t!(bridge::STATE_ENABLED)
            } else {
                t!(bridge::STATE_DISABLED)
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
        t!(bridge::FIELD_HOST_URL).as_ref(),
        14,
        ov.origin.render_spans(
            ov.focused == 0,
            t!(bridge::HOST_PLACEHOLDER).as_ref(),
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
    let token_placeholder_saved = t!(bridge::TOKEN_PLACEHOLDER_SAVED);
    let token_placeholder = t!(bridge::TOKEN_PLACEHOLDER);
    lines.push(styled_field_row(
        ov.focused == 1,
        w,
        t!(bridge::FIELD_JWT_TOKEN).as_ref(),
        14,
        ov.token.render_spans(
            ov.focused == 1,
            if ov.has_saved_token {
                token_placeholder_saved.as_ref()
            } else {
                token_placeholder.as_ref()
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
    let btn = button_span(ov.primary_label().as_ref(), ov.focused == 2, accent_color());
    let bw = btn.content.as_ref().width() as u16;
    hit_map.push_target(
        Rect::new(inner.x + 2, inner.y + 4, bw, 1),
        HitTarget::BridgeSubmit,
    );
    let mut button_row = vec![Span::raw("  "), btn];
    if ov.slot_count() > 3 {
        let secondary = button_span(ov.secondary_label().as_ref(), ov.focused == 3, warn_color());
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
