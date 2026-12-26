mod bridge_clicks;
mod form_clicks;
mod picker_clicks;
mod transcript_clicks;

use crossterm::event::KeyCode;

use super::completion_popup::{
    choose_slash_match, current_file_token, current_slash_matches, insert_file_completion,
};
use crate::tui_app::composer_commands::dispatch_composer_line;
use crate::tui_app::file_completion::matching_files;
use crate::tui_app::input::UiAction;
use crate::tui_app::input::pointer_folds::toggle_transcript_item;
use crate::tui_app::input_overlays::handle_overlay_key;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::pointer_connect_clicks::{
    dispatch_connect_click, dispatch_connect_form_click, is_connect_target,
};
use crate::tui_app::pointer_tiers_clicks::{dispatch_tiers_click, is_tiers_target};
use crate::tui_app::question_form::FormAction;
use crate::tui_app::render_approval::approval_choices;
use crate::tui_app::research_view::{open_research, show_research_pane, toggle_research_source};
use crate::tui_app::state::{FocusedTranscriptItem, RenderMetrics, TuiState};
use crate::tui_app::ui_chrome::HitTarget;
use bridge_clicks::{click_bridge_field, click_bridge_secondary, click_bridge_submit};
use form_clicks::{
    click_form_action, click_form_field, click_form_note, click_form_option, click_form_tab,
};
use picker_clicks::{click_picker_effort, click_picker_row, click_picker_search_input};
use transcript_clicks::{copy_code_block, open_worker_inspector, toggle_streaming_thought};

pub(crate) fn dispatch_click(
    state: &mut TuiState,
    target: &HitTarget,
    is_double: bool,
    metrics: &RenderMetrics,
    col: u16,
    row: u16,
) -> UiAction {
    if is_tiers_target(target) {
        return dispatch_tiers_click(state, target);
    }
    if is_connect_target(target) {
        return dispatch_connect_click(state, target, is_double, metrics, col);
    }
    if let Some(action) = dispatch_connect_form_click(state, target, metrics, col) {
        return action;
    }
    match target {
        HitTarget::Composer => {
            place_composer_cursor(state, metrics, col, row);
            UiAction::None
        }
        HitTarget::SlashItem(idx) => click_slash_item(state, *idx),
        HitTarget::FileCompletion(idx) => {
            click_file_completion(state, *idx);
            UiAction::None
        }
        HitTarget::ApprovalChoice(idx) => click_approval_choice(state, *idx),
        HitTarget::WelcomeAction(command) => dispatch_composer_line(state, command),
        HitTarget::ToastDismiss => {
            state.notifications.toast = None;
            UiAction::None
        }
        HitTarget::CloseOverlay => handle_overlay_key(state, KeyCode::Esc.into(), metrics),
        &HitTarget::PressKey(code) => handle_overlay_key(state, code.into(), metrics),
        HitTarget::StatusFusion
        | HitTarget::StatusHarnesses
        | HitTarget::StatusModel
        | HitTarget::StatusMode
        | HitTarget::StatusWorkers
        | HitTarget::StatusHelp
        | HitTarget::StatusForm
        | HitTarget::StatusScrollBottom => click_status_item(state, target),
        HitTarget::TranscriptFold(_)
        | HitTarget::StreamingThought(_)
        | HitTarget::ToolCard(_)
        | HitTarget::WorkerInspector(_)
        | HitTarget::Research(_)
        | HitTarget::ResearchPane(_)
        | HitTarget::ResearchSource(_)
        | HitTarget::CopyCodeBlock(_) => {
            click_transcript_item(state, target, metrics);
            UiAction::None
        }
        HitTarget::PickerRow(idx) => click_picker_row(state, *idx, is_double),
        HitTarget::PickerEffort => {
            click_picker_effort(state);
            UiAction::None
        }
        HitTarget::PickerSearchInput => {
            click_picker_search_input(state, metrics, col);
            UiAction::None
        }
        HitTarget::BridgeField(idx) => {
            click_bridge_field(state, *idx, metrics, col);
            UiAction::None
        }
        HitTarget::BridgeSubmit => click_bridge_submit(state),
        HitTarget::BridgeSecondary => click_bridge_secondary(state),
        HitTarget::FormField(idx) => {
            click_form_field(state, *idx, metrics, col);
            UiAction::None
        }
        HitTarget::FormTab(idx) => {
            click_form_tab(state, *idx);
            UiAction::None
        }
        HitTarget::FormOption(idx) => click_form_option(state, *idx),
        HitTarget::FormNote => {
            click_form_note(state);
            UiAction::None
        }
        HitTarget::FormSubmit => click_form_action(state, FormAction::Submit),
        HitTarget::FormDecline => click_form_action(state, FormAction::Decline),
        HitTarget::FormCancel => click_form_action(state, FormAction::Cancel),
        HitTarget::FormHide => {
            state.overlay.hide_open_form();
            UiAction::None
        }
        _ => UiAction::None,
    }
}

fn place_composer_cursor(state: &mut TuiState, metrics: &RenderMetrics, col: u16, row: u16) {
    state.focus_composer();
    state.overlay.approvals.focused_over_draft = false;
    let area = metrics.composer_area;
    state.composer.editor.move_to_visual_position(
        area.width as usize,
        area.height as usize,
        row.saturating_sub(area.y) as usize,
        col.saturating_sub(area.x) as usize,
    );
}

fn click_slash_item(state: &mut TuiState, idx: usize) -> UiAction {
    match current_slash_matches(state).get(idx) {
        Some(chosen) => choose_slash_match(state, chosen),
        None => UiAction::None,
    }
}

fn click_file_completion(state: &mut TuiState, idx: usize) {
    let Some(token) = current_file_token(state) else {
        return;
    };
    let found = matching_files(&state.composer, &token.query).get(idx);
    if let Some(path) = found.map(|candidate| candidate.path.clone()) {
        insert_file_completion(state, &path);
    }
}

fn click_approval_choice(state: &TuiState, idx: usize) -> UiAction {
    if state.overlay.approvals.answers_delayed() {
        return UiAction::None;
    }
    let Some(card) = state.overlay.approvals.current() else {
        return UiAction::None;
    };
    approval_choices(card)
        .get(idx)
        .map_or(UiAction::None, |decision| {
            UiAction::ResolvePermission(card.decision_id, *decision)
        })
}

fn click_status_item(state: &mut TuiState, target: &HitTarget) -> UiAction {
    match target {
        HitTarget::StatusFusion | HitTarget::StatusModel => UiAction::OpenTiers,
        HitTarget::StatusHarnesses => UiAction::OpenConnect,
        HitTarget::StatusMode => UiAction::OpenModePicker,
        HitTarget::StatusForm => UiAction::OpenFormOverlay,
        HitTarget::StatusWorkers => {
            state.toggle_workers_focus();
            UiAction::None
        }
        HitTarget::StatusHelp => {
            state.overlay.overlay = Some(Overlay::Help { scroll: 0 });
            UiAction::None
        }
        HitTarget::StatusScrollBottom => {
            if state.session.session_history.truncated_newer {
                return UiAction::JumpLatestHistory;
            }
            state.scroll_transcript_bottom();
            UiAction::None
        }
        _ => UiAction::None,
    }
}

fn click_transcript_item(state: &mut TuiState, target: &HitTarget, metrics: &RenderMetrics) {
    match target {
        HitTarget::TranscriptFold(key) => {
            toggle_transcript_item(state, FocusedTranscriptItem::Thought(*key));
        }
        HitTarget::StreamingThought(key) => toggle_streaming_thought(state, key),
        HitTarget::ToolCard(key) => {
            toggle_transcript_item(state, FocusedTranscriptItem::ToolCard(key.clone()));
        }
        HitTarget::WorkerInspector(session_id) => open_worker_inspector(state, session_id),
        HitTarget::Research(turn_id) => open_research(state, *turn_id),
        HitTarget::ResearchPane(pane) => show_research_pane(state, *pane),
        HitTarget::ResearchSource(index) => toggle_research_source(state, *index),
        HitTarget::CopyCodeBlock(idx) => copy_code_block(state, *idx, metrics),
        _ => {}
    }
}
