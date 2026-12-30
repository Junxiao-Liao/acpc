use std::path::{Component, Path};

use acpc_protocol::local_sessions::LocalSessionSummary;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;
use uuid::Uuid;

use rust_i18n::t;

use super::super::{pad_width, truncate_width};
use crate::strings::overlays;
use crate::time_ago::time_ago;
use crate::tui_app::markdown::wrap_words;
use crate::tui_app::overlay_state::{matching_sessions, session_display_title};
use crate::tui_app::state::TuiState;
use crate::tui_app::text_input::TextInput;
use crate::tui_app::theme::{
    accent_color, accent_style, err_color, row_focus_bg, text_color, text_muted_color,
    text_muted_style,
};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, SEARCH_LABEL_WIDTH, ScrollZone, full_row, render_dock_chrome,
    render_scrollbar, scroll_to_selection, search_input_width,
};

#[derive(Clone, Copy)]
pub(crate) struct SessionsDockView<'a> {
    pub selected: usize,
    pub scroll: usize,
    pub query: &'a TextInput,
    pub pending_delete: Option<&'a (Uuid, String)>,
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
        query,
        pending_delete,
        ..
    } = view;
    let filtered: Vec<_> = matching_sessions(sessions, query.value()).collect();
    let session_focused = selected > 0 && filtered.get(selected - 1).is_some();
    let hint = sessions_dock_hint(pending_delete.is_some(), session_focused, query.is_empty());
    let confirm_lines = session_delete_confirm_lines(pending_delete, area.width);
    let confirm_h = confirm_lines.len() as u16;
    let desired = ((filtered.len() + 1).clamp(3, 12) + 3) as u16 + confirm_h;
    let inner = render_dock_chrome(
        frame,
        area,
        desired,
        t!(overlays::SESSIONS_TITLE).as_ref(),
        hint.as_ref(),
        hit_map,
    );
    hit_map.push_scroll_zone(inner, ScrollZone::OverlayList);
    let shown_confirm_h = confirm_h.min(inner.height.saturating_sub(2));
    if shown_confirm_h > 0 {
        let confirm_area = Rect::new(inner.x, inner.y, inner.width, shown_confirm_h);
        frame.render_widget(Paragraph::new(confirm_lines), confirm_area);
    }
    let below_confirm = Rect::new(
        inner.x,
        inner.y.saturating_add(shown_confirm_h),
        inner.width,
        inner.height.saturating_sub(shown_confirm_h),
    );
    let placeholder = t!(overlays::SESSIONS_SEARCH_PLACEHOLDER);
    render_search_input_with_cursor(
        frame,
        below_confirm,
        query,
        &placeholder,
        pending_delete.is_none(),
        hit_map,
    );

    let list_area = Rect::new(
        below_confirm.x,
        below_confirm.y + 1,
        below_confirm.width,
        below_confirm.height.saturating_sub(1),
    );
    render_sessions_list(frame, list_area, state, &filtered, view, hit_map);
}

fn sessions_dock_hint(
    confirming_delete: bool,
    session_focused: bool,
    empty_query: bool,
) -> std::borrow::Cow<'static, str> {
    if confirming_delete {
        t!(overlays::SESSIONS_DELETE_HINT)
    } else if session_focused && empty_query {
        t!(overlays::SESSIONS_HINT_DEL)
    } else if session_focused {
        t!(overlays::SESSIONS_HINT_CTRL_D)
    } else {
        t!(overlays::SESSIONS_HINT)
    }
}

fn session_delete_confirm_lines(
    pending_delete: Option<&(Uuid, String)>,
    width: u16,
) -> Vec<Line<'static>> {
    pending_delete.map_or_default(|(_, title)| {
        let prompt = t!(overlays::CONFIRM_DELETE_SESSION, title = title);
        wrap_words(&prompt, usize::from(width).saturating_sub(4).max(1))
            .into_iter()
            .map(|row| {
                Line::from(Span::styled(
                    format!("  {}", row.text),
                    Style::default()
                        .fg(err_color())
                        .add_modifier(Modifier::BOLD),
                ))
            })
            .collect()
    })
}

fn render_sessions_list(
    frame: &mut Frame<'_>,
    list_area: Rect,
    state: &TuiState,
    filtered: &[&LocalSessionSummary],
    view: SessionsDockView<'_>,
    hit_map: &mut HitMap,
) {
    let SessionsDockView {
        selected, scroll, ..
    } = view;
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

pub(crate) fn render_search_input_with_cursor(
    frame: &mut Frame<'_>,
    inner: Rect,
    query: &TextInput,
    placeholder: &str,
    show_cursor: bool,
    hit_map: &mut HitMap,
) {
    let query_width = search_input_width(inner.width);
    let background = if show_cursor {
        row_focus_bg()
    } else {
        crate::tui_app::theme::surface_bg()
    };
    let label_style = if show_cursor {
        accent_style().bg(background).add_modifier(Modifier::BOLD)
    } else {
        text_muted_style().bg(background)
    };
    let mut search_spans = vec![Span::styled(t!(overlays::SEARCH_LABEL), label_style)];
    search_spans.extend(query.render_spans(
        show_cursor,
        placeholder,
        false,
        query_width,
        background,
    ));
    let search_area = Rect::new(inner.x, inner.y, inner.width.saturating_sub(1), 1);
    hit_map.push_target(search_area, HitTarget::PickerSearchInput);
    frame.render_widget(Paragraph::new(Line::from(search_spans)), search_area);
    if show_cursor {
        let column = query.cursor_visual_col(query_width) as u16;
        let cursor_x = inner.x.saturating_add(SEARCH_LABEL_WIDTH + column);
        if cursor_x < inner.x.saturating_add(inner.width) {
            frame.set_cursor_position((cursor_x, inner.y));
        }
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
    let title = session_display_title(item);
    let unknown_harness = t!(overlays::UNKNOWN_HARNESS);
    let harness = item
        .harness
        .as_deref()
        .unwrap_or_else(|| unknown_harness.as_ref());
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
