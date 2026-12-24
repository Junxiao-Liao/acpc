use crate::tui_app::screen_selection::ScreenSelection;
use crate::tui_app::selection::DragSelection;
use crate::tui_app::ui_chrome::{DividerId, HitTarget, ScrollZone};

pub(crate) struct ViewportState {
    pub follow_tail: bool,
    pub scroll_top: usize,
    pub hover_target: Option<HitTarget>,
    pub active_scrollbar_drag: Option<ScrollZone>,
    pub active_divider_drag: Option<DividerId>,
    pub drag_selection: Option<DragSelection>,
    pub screen_selection: Option<ScreenSelection>,
    pub workers_split_pct: u16,
    pub connect_split_pct: u16,
    pub tick: u64,
}

impl Default for ViewportState {
    fn default() -> Self {
        Self {
            follow_tail: true,
            scroll_top: 0,
            hover_target: None,
            active_scrollbar_drag: None,
            active_divider_drag: None,
            drag_selection: None,
            screen_selection: None,
            workers_split_pct: 70,
            connect_split_pct: 48,
            tick: 0,
        }
    }
}
