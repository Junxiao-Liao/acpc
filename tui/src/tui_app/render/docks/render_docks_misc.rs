use std::borrow::Cow;
use std::path::{Component, Path};

use acpc_protocol::local_sessions::LocalSessionSummary;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use rust_i18n::t;

use super::super::chrome_bars::bridge_status_color;
use super::super::{pad_width, truncate_width};
use crate::remote_bridge::BridgeStatus;
use crate::strings::{bridge, overlays};
use crate::tui_app::markdown::wrap_words;
use crate::tui_app::overlay_state::{BridgeOverlay, matching_sessions};
use crate::tui_app::state::{TuiState, on_one_line};
use crate::tui_app::text_input::TextInput;
use crate::tui_app::theme::{
    accent_color, err_style, row_focus_bg, surface_bg, text_color, text_faint_color,
    text_muted_color, text_muted_style, warn_color,
};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, ScrollZone, button_span, full_row, render_dock_chrome, render_scrollbar,
    scroll_to_selection, styled_field_row,
};

#[derive(Clone, Copy)]
pub(crate) struct SessionsDockView<'a> {
    pub selected: usize,
    pub scroll: usize,
    pub query: &'a TextInput,
}

const SEARCH_LABEL_WIDTH: u16 = 10;
const SEARCH_RESERVED_WIDTH: u16 = 14;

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
    let filtered: Vec<_> = matching_sessions(sessions, query.value()).collect();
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
    render_sessions_search(frame, inner, query, hit_map);

    let list_area = Rect::new(
        inner.x,
        inner.y + 1,
        inner.width,
        inner.height.saturating_sub(1),
    );
    let row_area_width = list_area.width.saturating_sub(1);
    let content_w = row_area_width as usize;
    let view_h = list_area.height as usize;
    let row_count = filtered.len() + 1;
    let start = scroll_to_selection(scroll, selected, row_count, view_h);
    let mut lines = Vec::new();
    for row in start..row_count.min(start + view_h) {
        let offset = row - start;
        if row == 0 {
            lines.push(new_session_row(selected == 0, content_w));
        } else if let Some(item) = filtered.get(row - 1) {
            lines.push(session_row(state, item, row == selected, content_w));
        }
        hit_map.push_target(
            Rect::new(list_area.x, list_area.y + offset as u16, row_area_width, 1),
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
        Rect::new(list_area.x, list_area.y, row_area_width, list_area.height),
    );
    if let Some(sb) = render_scrollbar(
        frame,
        list_area,
        row_count,
        view_h,
        start,
        state.viewport.active_scrollbar_drag == Some(ScrollZone::OverlayList),
    ) {
        hit_map.push_scrollbar(ScrollZone::OverlayList, sb);
    }
}

fn render_sessions_search(
    frame: &mut Frame<'_>,
    inner: Rect,
    query: &TextInput,
    hit_map: &mut HitMap,
) {
    let query_width = inner.width.saturating_sub(SEARCH_RESERVED_WIDTH) as usize;
    let mut search_spans = vec![Span::styled(
        t!(overlays::SESSIONS_SEARCH_LABEL),
        text_muted_style(),
    )];
    search_spans.extend(query.render_spans(
        true,
        t!(overlays::SESSIONS_SEARCH_PLACEHOLDER).as_ref(),
        false,
        query_width,
        row_focus_bg(),
    ));
    let search_area = Rect::new(inner.x, inner.y, inner.width.saturating_sub(1), 1);
    hit_map.push_target(search_area, HitTarget::PickerSearchInput);
    frame.render_widget(Paragraph::new(Line::from(search_spans)), search_area);
    let cursor_x = inner
        .x
        .saturating_add(SEARCH_LABEL_WIDTH + query.cursor_visual_col(query_width) as u16);
    if cursor_x < inner.x.saturating_add(inner.width) {
        frame.set_cursor_position((cursor_x, inner.y));
    }
}

fn new_session_row(selected: bool, width: usize) -> Line<'static> {
    full_row(
        selected,
        width,
        t!(overlays::NEW_SESSION).as_ref(),
        "",
        accent_color(),
        text_muted_color(),
    )
}

fn session_row(
    state: &TuiState,
    item: &LocalSessionSummary,
    selected: bool,
    width: usize,
) -> Line<'static> {
    let short = &item.id.to_string()[..8];
    let title = item
        .title
        .as_deref()
        .filter(|text| !text.trim().is_empty())
        .map_or_else(|| format!("#{short}"), str::to_owned);
    let unknown_harness = t!(overlays::UNKNOWN_HARNESS);
    let harness = item.harness.as_deref().unwrap_or(unknown_harness.as_ref());
    let last_used = if state.open_session_id() == Some(item.id) {
        t!(overlays::SESSION_IS_OPEN).into_owned()
    } else {
        time_ago(item.last_activity_ms)
    };
    let folder = other_folder(&item.cwd, &state.session.local_cwd);
    let detail = std::iter::once(harness.to_owned())
        .chain(folder)
        .chain(std::iter::once(last_used))
        .collect::<Vec<_>>()
        .join(" · ");
    let title_width = width.saturating_sub(detail.width() + 4).max(width / 3);
    full_row(
        selected,
        width,
        &pad_width(&truncate_width(&title, title_width), title_width),
        &detail,
        text_color(),
        text_muted_color(),
    )
}

fn other_folder(folder: &str, current: &Path) -> Option<String> {
    let path = Path::new(folder);
    let names: Vec<_> = path
        .components()
        .filter_map(|part| match part {
            Component::Normal(name) => Some(name.to_string_lossy()),
            _ => None,
        })
        .collect();
    let above = names.len().saturating_sub(2);
    let last_names = names.into_iter().skip(above).collect::<Vec<_>>().join("/");
    let shown = if last_names.is_empty() {
        folder.to_owned()
    } else {
        last_names
    };
    (path != current).then_some(shown)
}

fn time_ago(earlier_ms: i64) -> String {
    let now = std::time::UNIX_EPOCH
        .elapsed()
        .unwrap_or_default()
        .as_millis();
    let earlier = u128::try_from(earlier_ms).unwrap_or_default();
    let minutes = now.saturating_sub(earlier) / 60_000;
    match (minutes, minutes / 60, minutes / (24 * 60)) {
        (0, _, _) => t!(overlays::JUST_NOW),
        (minutes, 0, _) => t!(overlays::MINUTES_AGO, count = minutes),
        (_, hours, 0) => t!(overlays::HOURS_AGO, count = hours),
        (_, _, days) => t!(overlays::DAYS_AGO, count = days),
    }
    .into_owned()
}

pub(crate) fn render_bridge_dock(
    frame: &mut Frame<'_>,
    area: Rect,
    ov: &BridgeOverlay,
    status: Option<&BridgeStatus>,
    hit_map: &mut HitMap,
) {
    let error_lines = bridge_error_lines(&ov.error, area.width as usize);
    let inner = render_dock_chrome(
        frame,
        area,
        8 + error_lines.len().max(1) as u16,
        t!(bridge::DOCK_TITLE).as_ref(),
        t!(bridge::DOCK_HINT).as_ref(),
        hit_map,
    );
    let width = inner.width as usize;
    let field_width = width.saturating_sub(20).max(12);
    let token_placeholder = if ov.has_saved_token {
        t!(bridge::TOKEN_PLACEHOLDER_SAVED)
    } else {
        t!(bridge::TOKEN_PLACEHOLDER)
    };
    let fields = [
        BridgeField {
            label: t!(bridge::FIELD_HOST_URL),
            input: &ov.origin,
            placeholder: t!(bridge::HOST_PLACEHOLDER),
            masked: false,
        },
        BridgeField {
            label: t!(bridge::FIELD_JWT_TOKEN),
            input: &ov.token,
            placeholder: token_placeholder,
            masked: true,
        },
    ];
    let mut lines = vec![bridge_status_line(ov, status)];
    for (index, field) in fields.iter().enumerate() {
        let row_y = inner.y + lines.len() as u16;
        let focused = ov.focused == index;
        lines.push(field.line(focused, width, field_width));
        hit_map.push_target(
            Rect::new(inner.x, row_y, inner.width, 1),
            HitTarget::BridgeField(index),
        );
        if focused {
            let cursor_x = inner
                .x
                .saturating_add(16 + field.input.cursor_visual_col(field_width) as u16);
            if cursor_x < inner.x.saturating_add(inner.width) {
                frame.set_cursor_position((cursor_x, row_y));
            }
        }
    }
    lines.push(Line::raw(""));
    let button_y = inner.y + lines.len() as u16;
    lines.push(bridge_button_line(ov, inner.x, button_y, hit_map));
    lines.extend(error_lines);
    frame.render_widget(Paragraph::new(lines), inner);
}

fn bridge_error_lines(error: &str, width: usize) -> Vec<Line<'static>> {
    if error.is_empty() {
        return Vec::new();
    }
    wrap_words(&on_one_line(error), width.saturating_sub(4).max(8))
        .into_iter()
        .enumerate()
        .map(|(index, row)| {
            let marker = if index == 0 { "  × " } else { "    " };
            Line::styled(format!("{marker}{}", row.text), err_style())
        })
        .collect()
}

struct BridgeField<'a> {
    label: Cow<'a, str>,
    input: &'a TextInput,
    placeholder: Cow<'a, str>,
    masked: bool,
}

impl BridgeField<'_> {
    fn line(&self, focused: bool, width: usize, field_width: usize) -> Line<'static> {
        let background = if focused {
            row_focus_bg()
        } else {
            surface_bg()
        };
        styled_field_row(
            focused,
            width,
            self.label.as_ref(),
            14,
            self.input.render_spans(
                focused,
                self.placeholder.as_ref(),
                self.masked,
                field_width,
                background,
            ),
            "",
        )
    }
}

fn bridge_status_line(ov: &BridgeOverlay, status: Option<&BridgeStatus>) -> Line<'static> {
    let (state, color) = match status {
        Some(status) => (status.label(), bridge_status_color(status)),
        None if ov.enabled => (t!(bridge::STATE_ENABLED), warn_color()),
        None => (t!(bridge::STATE_DISABLED), text_faint_color()),
    };
    Line::from(vec![
        Span::styled(t!(bridge::STATUS_LABEL), text_muted_style()),
        Span::styled(state, Style::default().fg(color)),
    ])
}

fn bridge_button_line(ov: &BridgeOverlay, x: u16, y: u16, hit_map: &mut HitMap) -> Line<'static> {
    let primary = button_span(ov.primary_label().as_ref(), ov.focused == 2, accent_color());
    let primary_width = primary.content.as_ref().width() as u16;
    hit_map.push_target(
        Rect::new(x + 2, y, primary_width, 1),
        HitTarget::BridgeSubmit,
    );
    let mut spans = vec![Span::raw("  "), primary];
    if ov.slot_count() > 3 {
        let secondary = button_span(ov.secondary_label().as_ref(), ov.focused == 3, warn_color());
        let secondary_width = secondary.content.as_ref().width() as u16;
        hit_map.push_target(
            Rect::new(x + 4 + primary_width, y, secondary_width, 1),
            HitTarget::BridgeSecondary,
        );
        spans.push(Span::raw("  "));
        spans.push(secondary);
    }
    Line::from(spans)
}
