use crate::tui_app::form_input::carry_out;
use crate::tui_app::form_state::{FormFieldKind, FormLayout, FormState};
use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::question_form::{FormAction, QuestionFocus, QuestionForm};
use crate::tui_app::state::{RenderMetrics, TuiState};
use crate::tui_app::theme::FOCUS_GUTTER;
use crate::tui_app::ui_chrome::HitTarget;
use unicode_width::UnicodeWidthStr;

pub(super) fn click_form_field(
    state: &mut TuiState,
    index: usize,
    metrics: &RenderMetrics,
    column: u16,
) {
    let Some(form) = open_form(state) else {
        return;
    };
    let FormLayout::Fields(fields) = &mut form.layout else {
        return;
    };
    let value_column = 1 + FOCUS_GUTTER.width() + fields.label_width();
    let Some(field) = fields.fields.get_mut(index) else {
        return;
    };
    fields.selected = index;
    match &mut field.kind {
        FormFieldKind::Text(input) | FormFieldKind::Number { text: input, .. } => {
            if let Some(row) = metrics
                .hit_map
                .rect_for_target(&HitTarget::FormField(index))
            {
                input.move_cursor_to_visual_col(
                    usize::from(row.width)
                        .saturating_sub(value_column + 2)
                        .max(1),
                    usize::from(column.saturating_sub(row.x)).saturating_sub(value_column),
                );
            }
        }
        FormFieldKind::Boolean(value) => *value = !*value,
        FormFieldKind::Enum { options, selected } => {
            *selected = (*selected + 1) % options.len().max(1);
        }
    }
}

pub(super) fn click_form_tab(state: &mut TuiState, index: usize) {
    if let Some(questions) = open_questions(state) {
        questions.go_to_tab(index);
    }
}

pub(super) fn click_form_note(state: &mut TuiState) {
    if let Some(questions) = open_questions(state) {
        questions.focus = QuestionFocus::Note;
    }
}

pub(super) fn click_form_option(state: &mut TuiState, index: usize) -> UiAction {
    let action = open_questions(state).and_then(|questions| questions.activate_row(index));
    match action {
        Some(action) => click_form_action(state, action),
        None => UiAction::None,
    }
}

pub(super) fn click_form_action(state: &mut TuiState, action: FormAction) -> UiAction {
    open_form(state).map_or(UiAction::None, |form| carry_out(form, action))
}

fn open_form(state: &mut TuiState) -> Option<&mut FormState> {
    match state.overlay.overlay.as_mut() {
        Some(Overlay::Form(form)) if !form.resolving => {
            form.scrolled_to = None;
            form.confirm_cancel = false;
            Some(form)
        }
        _ => None,
    }
}

fn open_questions(state: &mut TuiState) -> Option<&mut QuestionForm> {
    match &mut open_form(state)?.layout {
        FormLayout::Questions(questions) => Some(questions),
        FormLayout::Fields(_) => None,
    }
}
