use std::time::{Duration, Instant};

use acpc_core::approvals::{FormChoiceView, FormView};
use acpc_protocol::elicitation::FormNote;
use serde_json::{Map, Value};
use unicode_width::UnicodeWidthStr;
use uuid::Uuid;

use crate::tui_app::form_build::{
    build_field_answer, build_fields, build_question_answer, build_question_form,
    should_use_question_layout,
};
use crate::tui_app::question_form::QuestionForm;
use crate::tui_app::text_input::TextInput;

const FORM_GRACE: Duration = Duration::from_millis(250);

#[derive(Clone)]
pub(crate) enum FormFieldKind {
    Text(TextInput),
    Number {
        text: TextInput,
        integer: bool,
    },
    Boolean(bool),
    Enum {
        options: Vec<FormChoiceView>,
        selected: usize,
    },
}

#[derive(Clone)]
pub(crate) struct FormField {
    pub key: String,
    pub label: String,
    pub required: bool,
    pub kind: FormFieldKind,
}

impl FormField {
    pub(crate) fn shown_label(&self) -> String {
        let mark = if self.required { "*" } else { "" };
        format!("{}{mark}", self.label)
    }
}

#[derive(Clone)]
pub(crate) struct FieldsForm {
    pub fields: Vec<FormField>,
    pub selected: usize,
}

impl FieldsForm {
    pub(crate) fn label_width(&self) -> usize {
        self.fields
            .iter()
            .map(|field| field.shown_label().width() + 2)
            .max()
            .unwrap_or(0)
    }
}

#[derive(Clone)]
pub(crate) enum FormLayout {
    Questions(QuestionForm),
    Fields(FieldsForm),
}

#[derive(Clone)]
pub(crate) struct FormState {
    pub decision_id: Uuid,
    pub message: String,
    pub layout: FormLayout,
    pub scrolled_to: Option<usize>,
    pub error: String,
    pub confirm_cancel: bool,
    pub resolving: bool,
    opened_by_itself_at: Option<Instant>,
}

impl FormState {
    pub(crate) fn in_grace(&self) -> bool {
        self.opened_by_itself_at
            .is_some_and(|opened_at| opened_at.elapsed() < FORM_GRACE)
    }

    pub(crate) fn note_opened_by_itself(&mut self) {
        self.opened_by_itself_at = Some(Instant::now());
    }

    pub(crate) fn note_opened_by_user(&mut self) {
        self.opened_by_itself_at = None;
    }

    pub(crate) fn from_view(view: &FormView) -> Self {
        let layout = if should_use_question_layout(&view.fields) {
            FormLayout::Questions(build_question_form(&view.fields))
        } else {
            FormLayout::Fields(FieldsForm {
                fields: build_fields(&view.fields),
                selected: 0,
            })
        };
        Self {
            decision_id: view.card.decision_id,
            message: view.card.message.clone(),
            layout,
            scrolled_to: None,
            error: String::new(),
            confirm_cancel: false,
            resolving: false,
            opened_by_itself_at: None,
        }
    }

    pub(crate) fn build_answer(&mut self) -> Result<(Map<String, Value>, Vec<FormNote>), String> {
        match &mut self.layout {
            FormLayout::Fields(form) => {
                build_field_answer(&form.fields).map(|content| (content, Vec::new()))
            }
            FormLayout::Questions(questions) => {
                build_question_answer(questions).map_err(|problem| {
                    questions.go_to_tab(problem.question);
                    problem.message
                })
            }
        }
    }
}
