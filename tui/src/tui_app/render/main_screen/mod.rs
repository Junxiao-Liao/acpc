mod composer_dock;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};

use acpc_protocol::approvals::PermissionCard;

use self::composer_dock::{
    place_composer_cursor, render_completion_popup, render_composer, render_composer_rule,
};
use super::chrome_bars::{render_header, render_status_bar};
use super::core::render_hairline;
use crate::tui_app::render_approval::{
    ApprovalRenderState, approval_height_for, render_approval_card,
};
use crate::tui_app::render_transcript::render_body;
use crate::tui_app::state::{RenderMetrics, TuiState, WorkersFocus};
use crate::tui_app::theme::border_color;
use crate::tui_app::ui_chrome::{HitMap, ScrollZone};
use crate::tui_app::worker_display::{active_actor_label, worker_actor_label};

pub(super) fn render_main_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    metrics: &mut RenderMetrics,
) {
    let approval_height = state
        .overlay
        .pending_permissions
        .first()
        .map_or(0, |card| approval_height_for(area.width, card));
    let composer_max = (area.height / 3).clamp(1, 6) as usize;
    let composer_rows = state
        .composer
        .editor
        .visual_height(area.width as usize, composer_max);
    let [
        header_area,
        header_rule_area,
        body_area,
        approval_area,
        composer_rule_area,
        composer_area,
        footer_area,
    ] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(4),
        Constraint::Length(approval_height),
        Constraint::Length(1),
        Constraint::Length(composer_rows),
        Constraint::Length(1),
    ])
    .areas(area);

    metrics.composer_area = composer_area;
    render_header(frame, header_area, state, &mut metrics.hit_map);
    render_hairline(frame, header_rule_area, border_color());
    render_body(frame, body_area, state, metrics);
    if approval_height > 0 {
        render_first_approval(frame, approval_area, state, &mut metrics.hit_map);
    }
    render_composer_rule(frame, composer_rule_area, state, metrics);
    let rendered_composer = render_composer(frame, composer_area, state, metrics);
    render_status_bar(frame, footer_area, state, &mut metrics.hit_map);

    if state.overlay.overlay.is_none() {
        render_completion_popup(frame, composer_rule_area, state, &mut metrics.hit_map);
        if let Some(rendered) = rendered_composer
            && (state.overlay.pending_permissions.is_empty() || !state.composer.editor.is_empty())
            && state.streaming.workers_focus == WorkersFocus::None
        {
            place_composer_cursor(frame, composer_area, &rendered);
        }
    }
}

fn render_first_approval(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    hit_map: &mut HitMap,
) {
    let Some(card) = state.overlay.pending_permissions.first() else {
        return;
    };
    render_approval_card(
        frame,
        area,
        card,
        approval_actor_label(card, state).as_deref(),
        ApprovalRenderState {
            selected: (state.streaming.workers_focus == WorkersFocus::None)
                .then_some(state.overlay.approval_selected),
            in_grace: state.approval_in_grace(),
            scroll: state.overlay.approval_scroll,
            scrollbar_dragging: state.viewport.active_scrollbar_drag == Some(ScrollZone::Approval),
        },
        hit_map,
    );
}

fn approval_actor_label(card: &PermissionCard, state: &TuiState) -> Option<String> {
    let workers = &state.streaming.workers;
    card.origin
        .as_deref()
        .and_then(|origin| {
            workers
                .values()
                .find(|worker| {
                    origin == worker.name
                        || origin == worker.session_id
                        || origin.ends_with(&format!(" · {}", worker.name))
                })
                .or_else(|| {
                    workers
                        .values()
                        .find(|worker| origin.contains(&worker.session_id))
                })
        })
        .map(|worker| worker_actor_label(worker, state))
        .filter(|label| !label.is_empty())
        .or_else(|| active_actor_label(state))
}
