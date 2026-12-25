use acpc_protocol::capabilities::SessionConfigChoice;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::widgets::Paragraph;

use rust_i18n::t;

use crate::strings::overlays;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{ok_color, text_color, text_muted_color};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, ScrollZone, full_row, render_dock_chrome, render_scrollbar,
    scroll_to_selection,
};

#[derive(Clone, Copy)]
pub(crate) struct ModePickerView {
    pub selected: usize,
    pub scroll: usize,
}

pub(crate) fn render_mode_picker_dock(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    modes: &[SessionConfigChoice],
    view: ModePickerView,
    hit_map: &mut HitMap,
) {
    let ModePickerView { selected, scroll } = view;
    let desired = (modes.len().clamp(3, 10) + 2) as u16;
    let inner = render_dock_chrome(
        frame,
        area,
        desired,
        t!(overlays::MODE_TITLE).as_ref(),
        t!(overlays::MODE_HINT).as_ref(),
        hit_map,
    );
    hit_map.push_scroll_zone(inner, ScrollZone::OverlayList);
    let view_h = inner.height as usize;
    let content_w = inner.width.saturating_sub(1) as usize;
    let start = scroll_to_selection(scroll, selected, modes.len(), view_h);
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
        lines.push(full_row(
            abs == selected,
            content_w,
            &left,
            choice.description.as_deref().unwrap_or_default(),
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
        state.viewport.active_scrollbar_drag == Some(ScrollZone::OverlayList),
    ) {
        hit_map.push_scrollbar(ScrollZone::OverlayList, sb);
    }
}
