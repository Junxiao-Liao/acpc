use std::collections::BTreeSet;

use crossterm::event::KeyCode;
use uuid::Uuid;

use super::run_state::ResearchRun;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::{RenderMetrics, TuiState};
use crate::tui_app::ui_chrome::{HitTarget, ScrollZone};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ResearchPane {
    Report,
    Sources,
    Activity,
}

#[derive(Clone)]
pub(crate) struct ResearchView {
    pub turn_id: Uuid,
    pub pane: ResearchPane,
    pub scroll: usize,
    pub selected: usize,
    pub follows_selection: bool,
    pub open_pages: BTreeSet<String>,
}

pub(crate) fn panes_of(run: &ResearchRun) -> &'static [ResearchPane] {
    if run.report.is_some() {
        &[
            ResearchPane::Report,
            ResearchPane::Sources,
            ResearchPane::Activity,
        ]
    } else {
        &[ResearchPane::Sources, ResearchPane::Activity]
    }
}

pub(crate) fn open_research(state: &mut TuiState, turn_id: Uuid) {
    let Some(run) = state.streaming.research_runs.get(&turn_id) else {
        return;
    };
    let pane = if run.report.is_some() {
        ResearchPane::Report
    } else if run.passages.is_empty() {
        ResearchPane::Activity
    } else {
        ResearchPane::Sources
    };
    state.overlay.overlay = Some(Overlay::Research(Box::new(ResearchView {
        turn_id,
        pane,
        scroll: 0,
        selected: 0,
        follows_selection: false,
        open_pages: BTreeSet::new(),
    })));
}

pub(crate) fn open_lowest_visible_research(state: &mut TuiState, metrics: &RenderMetrics) {
    let visible = metrics.hit_map.lowest_target(|target| match target {
        HitTarget::Research(turn_id) => Some(*turn_id),
        _ => None,
    });
    if let Some(turn_id) = visible {
        open_research(state, turn_id);
    }
}

pub(crate) fn handle_research_view_key(
    state: &TuiState,
    view: &mut ResearchView,
    code: KeyCode,
    metrics: &RenderMetrics,
) {
    let Some(run) = state.streaming.research_runs.get(&view.turn_id) else {
        return;
    };
    let scrollbar = metrics.hit_map.scrollbar_for_zone(ScrollZone::OverlayList);
    let (current, last, page) = scrollbar.map_or((0, 0, 1), |bar| {
        (
            bar.offset,
            bar.max_offset,
            bar.viewport_items.saturating_sub(1).max(1),
        )
    });
    view.scroll = current;
    view.follows_selection = false;
    match code {
        KeyCode::Left => view.step_pane(run, false),
        KeyCode::Right => view.step_pane(run, true),
        KeyCode::PageUp => view.scroll = current.saturating_sub(page),
        KeyCode::PageDown => view.scroll = current.saturating_add(page).min(last),
        _ if view.pane == ResearchPane::Sources => view.select_source(run, code),
        KeyCode::Up => view.scroll = current.saturating_sub(1),
        KeyCode::Down => view.scroll = current.saturating_add(1).min(last),
        KeyCode::Home => view.scroll = 0,
        KeyCode::End => view.scroll = last,
        _ => {}
    }
}

pub(crate) fn show_research_pane(state: &mut TuiState, pane: ResearchPane) {
    if let Some(Overlay::Research(view)) = &mut state.overlay.overlay {
        view.show_pane(pane);
    }
}

pub(crate) fn toggle_research_source(state: &mut TuiState, index: usize) {
    if let Some(Overlay::Research(view)) = &mut state.overlay.overlay
        && let Some(run) = state.streaming.research_runs.get(&view.turn_id)
    {
        view.toggle_source(run, index);
    }
}

impl ResearchView {
    fn show_pane(&mut self, pane: ResearchPane) {
        if self.pane != pane {
            self.pane = pane;
            self.scroll = 0;
            self.follows_selection = pane == ResearchPane::Sources;
        }
    }

    fn step_pane(&mut self, run: &ResearchRun, forward: bool) {
        let panes = panes_of(run);
        let current = panes.iter().position(|pane| *pane == self.pane);
        let next = current.map(|current| {
            if forward {
                current + 1
            } else {
                current.wrapping_sub(1)
            }
        });
        if let Some(pane) = next.and_then(|next| panes.get(next)) {
            self.show_pane(*pane);
        }
    }

    fn select_source(&mut self, run: &ResearchRun, code: KeyCode) {
        let last = run.sources().len().saturating_sub(1);
        let current = self.selected.min(last);
        self.follows_selection = true;
        self.selected = match code {
            KeyCode::Up => current.saturating_sub(1),
            KeyCode::Down => current.saturating_add(1).min(last),
            KeyCode::Home => 0,
            KeyCode::End => last,
            _ => current,
        };
        if code == KeyCode::Enter {
            self.toggle_source(run, current);
        }
    }

    fn toggle_source(&mut self, run: &ResearchRun, index: usize) {
        self.selected = index;
        self.follows_selection = true;
        if let Some(source) = run.sources().get(index)
            && !self.open_pages.remove(source.page)
        {
            self.open_pages.insert(source.page.to_owned());
        }
    }
}
