mod composer_dock;
mod header;
mod status_bar;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};

use acpc_protocol::approvals::PermissionCard;
use rust_i18n::t;

use self::composer_dock::{
    place_composer_cursor, render_completion_popup, render_composer, render_composer_rule,
};
use self::header::render_header;
pub(crate) use self::status_bar::pending_op_status;
use self::status_bar::render_status_bar;
use super::core::render_hairline;
use crate::strings::app;
use crate::tui_app::form_state::FormState;
use crate::tui_app::forms::FormDock;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::render_approval::{
    ApprovalCard, ApprovalInteraction, ApprovalSubject, WrappedApproval,
};
use crate::tui_app::render_transcript::render_body;
use crate::tui_app::state::{RenderMetrics, TuiState};
use crate::tui_app::theme::border_color;
use crate::tui_app::ui_chrome::ScrollZone;
use crate::tui_app::worker_display::{active_actor_label, worker_actor_label};

const FIXED_ROWS: u16 = 5;
const TRANSCRIPT_ROWS: u16 = 4;
const SMALLEST_CARD_ROWS: u16 = 7;
const DRAFT_ROWS_UNDER_A_CARD: usize = 3;

pub(super) fn render_main_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    metrics: &mut RenderMetrics,
) {
    if let Some(Overlay::Form(form)) = &state.overlay.overlay {
        render_screen_with_form(frame, area, state, form, metrics);
        return;
    }
    let approval_waits = state.overlay.approvals.current().is_some();
    let composer_max = (area.height / 3).clamp(1, 6) as usize;
    let composer_rows = state.composer.editor.visual_height(
        area.width as usize,
        if approval_waits {
            composer_max.min(DRAFT_ROWS_UNDER_A_CARD)
        } else {
            composer_max
        },
    );
    let interaction = ApprovalInteraction {
        selected: state.overlay.approvals.selected,
        has_focus: state.approval_has_focus(),
        scroll: state.overlay.approvals.scroll,
        scrollbar_dragging: state.viewport.active_scrollbar_drag == Some(ScrollZone::Approval),
    };
    let free_rows_with_bottom_rule = area.height.saturating_sub(FIXED_ROWS + composer_rows);
    let bottom_rule_rows =
        u16::from(!(approval_waits && free_rows_with_bottom_rule < SMALLEST_CARD_ROWS));
    let free_rows = area
        .height
        .saturating_sub(FIXED_ROWS - 1 + bottom_rule_rows + composer_rows);
    let card_rows = free_rows
        .saturating_sub(TRANSCRIPT_ROWS)
        .max(SMALLEST_CARD_ROWS.min(free_rows));
    let approval_card = current_approval_card(
        state,
        &interaction,
        area.width,
        &mut metrics.wrapped_approval,
    )
    .map(|card| card.within(card_rows));
    let approval_height = approval_card
        .as_ref()
        .map_or(0, |card| card.height().min(card_rows));
    let [
        header_area,
        header_rule_area,
        body_area,
        approval_area,
        composer_rule_area,
        composer_area,
        composer_bottom_rule_area,
        footer_area,
    ] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(TRANSCRIPT_ROWS.min(free_rows - approval_height)),
        Constraint::Length(approval_height),
        Constraint::Length(1),
        Constraint::Length(composer_rows),
        Constraint::Length(bottom_rule_rows),
        Constraint::Length(1),
    ])
    .areas(area);

    metrics.composer_area = composer_area;
    render_header(frame, header_area, state, &mut metrics.hit_map);
    render_hairline(frame, header_rule_area, border_color());
    render_body(frame, body_area, state, metrics);
    if let Some(card) = approval_card {
        card.render(frame, approval_area, &interaction, &mut metrics.hit_map);
    }
    render_composer_rule(frame, composer_rule_area, state, metrics);
    let rendered_composer = render_composer(frame, composer_area, state, metrics);
    if bottom_rule_rows > 0 {
        render_hairline(frame, composer_bottom_rule_area, border_color());
    }
    render_status_bar(frame, footer_area, body_area, state, &mut metrics.hit_map);

    if state.overlay.overlay.is_none() {
        render_completion_popup(frame, composer_rule_area, state, &mut metrics.hit_map);
        if let Some(rendered) = rendered_composer
            && !interaction.has_focus
            && state.composer_has_focus()
        {
            place_composer_cursor(frame, composer_area, &rendered);
        }
    }
}

fn render_screen_with_form(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    form: &FormState,
    metrics: &mut RenderMetrics,
) {
    let dock = FormDock::new(form, state.overlay.approvals.cards.len(), area.width);
    let [header_area, header_rule_area, body_area, dock_area] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(dock.height(area.height)),
    ])
    .areas(area);
    metrics.composer_area = Rect::default();
    render_header(frame, header_area, state, &mut metrics.hit_map);
    render_hairline(frame, header_rule_area, border_color());
    render_body(frame, body_area, state, metrics);
    let scrollbar_dragging = state.viewport.active_scrollbar_drag == Some(ScrollZone::Form);
    dock.render(frame, dock_area, scrollbar_dragging, &mut metrics.hit_map);
}

fn current_approval_card(
    state: &TuiState,
    interaction: &ApprovalInteraction,
    width: u16,
    last_wrapped: &mut Option<WrappedApproval>,
) -> Option<ApprovalCard> {
    let card = state.overlay.approvals.current()?;
    let subject = ApprovalSubject {
        card,
        origin: &approval_origin(card, state),
        waiting_cards: state.overlay.approvals.cards.len(),
        session_cwd: &state.session.local_cwd,
    };
    Some(ApprovalCard::new(
        &subject,
        interaction,
        width,
        last_wrapped,
    ))
}

fn approval_origin(card: &PermissionCard, state: &TuiState) -> String {
    let lead = t!(app::LEAD_LABEL);
    let origin = card.origin.as_deref().unwrap_or_else(|| lead.as_ref());
    match approval_actor_label(card, state) {
        Some(actor) => format!("{origin} · {actor}"),
        None => origin.to_owned(),
    }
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
