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
};

pub(crate) struct ModePickerView {
    pub native: bool,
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
    let ModePickerView {
        native,
        selected,
        scroll,
    } = view;
    let desired = (modes.len().clamp(3, 10) + 2) as u16;
    let title = if native {
        t!(overlays::MODE_TITLE_NATIVE)
    } else {
        t!(overlays::MODE_TITLE_CLIENT)
    };
    let inner = render_dock_chrome(
        frame,
        area,
        desired,
        title.as_ref(),
        t!(overlays::MODE_HINT).as_ref(),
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
            .map_or_else(
                || choice.value.clone(),
                |desc| format!("{} · {desc}", choice.value),
            );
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
        state.viewport.active_scrollbar_drag == Some(ScrollZone::OverlayList),
    ) {
        hit_map.push_scrollbar(ScrollZone::OverlayList, sb);
    }
}
