use acpc_protocol::capabilities::SessionConfigChoice;
use ratatui::Frame;
use ratatui::layout::Rect;
use rust_i18n::t;

use super::choice_list::{Choice, ChoiceList};
use crate::strings::overlays;
use crate::tui_app::preference_actions::effective_mode_id;
use crate::tui_app::state::{TuiState, on_one_line};
use crate::tui_app::ui_chrome::{HitMap, ScrollZone, render_dock_chrome};

const MAX_LIST_ROWS: usize = 10;

pub(super) fn mode_list(
    state: &TuiState,
    modes: &[SessionConfigChoice],
    selected: usize,
    scroll: usize,
) -> ChoiceList {
    let current = effective_mode_id(state);
    ChoiceList {
        choices: modes
            .iter()
            .map(|mode| Choice {
                name: mode.name.clone(),
                detail: mode.description.as_deref().map_or_default(on_one_line),
                is_current: mode.value.eq_ignore_ascii_case(&current),
            })
            .collect(),
        selected,
        scroll,
        scrollbar_dragging: state.viewport.active_scrollbar_drag == Some(ScrollZone::OverlayList),
    }
}

pub(super) fn render_mode_picker_dock(
    frame: &mut Frame<'_>,
    area: Rect,
    modes: &ChoiceList,
    hit_map: &mut HitMap,
) {
    let rows = (modes.choices.len() + modes.tallest_choice(area.width)).saturating_sub(1);
    let inner = render_dock_chrome(
        frame,
        area,
        (rows.clamp(3, MAX_LIST_ROWS) + 2) as u16,
        t!(overlays::MODE_TITLE).as_ref(),
        t!(overlays::MODE_HINT).as_ref(),
        hit_map,
    );
    hit_map.push_scroll_zone(inner, ScrollZone::OverlayList);
    modes.render(frame, inner, hit_map);
}
