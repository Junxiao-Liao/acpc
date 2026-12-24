use acpc_protocol::elicitation::FormDecision;

use crate::tui_app::form_input::{activate_question_row, submit_form};
use crate::tui_app::form_state::{
    FormFieldKind, FormLayout, FormState, QuestionFocus, QuestionForm,
};
use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::{RenderMetrics, TuiState};
use crate::tui_app::ui_chrome::HitTarget;

pub(super) fn click_form_field(
    state: &mut TuiState,
    idx: usize,
    metrics: &RenderMetrics,
    col: u16,
) {
    let Some(Overlay::Form(form)) = state.overlay.overlay.as_mut() else {
        return;
    };
    let Some(field) = form.fields.get_mut(idx) else {
        return;
    };
    form.selected = idx;
    let Some(rect) = metrics.hit_map.rect_for_target(&HitTarget::FormField(idx)) else {
        return;
    };
    match &mut field.kind {
        FormFieldKind::Text(input) | FormFieldKind::Number { text: input, .. } => input
            .move_cursor_to_visual_col(
                rect.width.saturating_sub(24).max(8) as usize,
                col.saturating_sub(rect.x + 20) as usize,
            ),
        FormFieldKind::Boolean(value) => *value = !*value,
        FormFieldKind::Enum { options, selected } => {
            if !options.is_empty() {
                *selected = (*selected + 1) % options.len();
            }
        }
        FormFieldKind::MultiSelect {
            checked, cursor, ..
        } => {
            if let Some(slot) = checked.get_mut(*cursor) {
                *slot = !*slot;
            }
        }
    }
}

pub(super) fn click_form_tab(state: &mut TuiState, idx: usize) {
    if let Some(qform) = open_question_form(state) {
        qform.go_to_tab(idx);
    }
}

pub(super) fn click_form_note(state: &mut TuiState) {
    if let Some(qform) = open_question_form(state) {
        qform.focus = QuestionFocus::Note;
    }
}

fn open_question_form(state: &mut TuiState) -> Option<&mut QuestionForm> {
    match state.overlay.overlay.as_mut() {
        Some(Overlay::Form(FormState {
            layout: FormLayout::Questions(qform),
            ..
        })) => Some(qform),
        _ => None,
    }
}

pub(super) fn click_form_option(state: &mut TuiState, idx: usize) -> UiAction {
    act_on_open_form(state, |form, state| {
        let in_grace = form.in_grace();
        activate_question_row(form, state, idx, in_grace)
    })
}

pub(super) fn click_form_submit(state: &mut TuiState) -> UiAction {
    act_on_open_form(state, submit_form)
}

pub(super) fn decline_form(state: &mut TuiState) -> UiAction {
    resolve_open_form(state, FormDecision::Decline)
}

pub(super) fn dismiss_form(state: &mut TuiState) -> UiAction {
    resolve_open_form(state, FormDecision::Cancel)
}

fn resolve_open_form(state: &mut TuiState, decision: FormDecision) -> UiAction {
    act_on_open_form(state, |form, _| {
        form.resolving = true;
        UiAction::ResolveForm(form.decision_id, decision)
    })
}

fn act_on_open_form(
    state: &mut TuiState,
    act: impl FnOnce(&mut FormState, &mut TuiState) -> UiAction,
) -> UiAction {
    let Some(Overlay::Form(mut form)) = state.overlay.overlay.take() else {
        return UiAction::None;
    };
    let action = act(&mut form, state);
    state.overlay.overlay = Some(Overlay::Form(form));
    action
}
