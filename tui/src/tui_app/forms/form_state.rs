use std::time::{Duration, Instant};

use acpc_core::approvals::{FormChoiceView, FormView};
use acpc_protocol::elicitation::ElicitationCard;
use serde_json::{Map, Value};
use uuid::Uuid;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::form_build::{
    build_compact_answer, build_compact_kind, build_question_answer, build_question_form,
    should_use_question_layout,
};
use crate::tui_app::text_input::TextInput;

const FORM_GRACE_MS: u64 = 250;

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
    MultiSelect {
        options: Vec<FormChoiceView>,
        checked: Vec<bool>,
        cursor: usize,
    },
}

#[derive(Clone)]
pub(crate) struct FormField {
    pub key: String,
    pub label: String,
    pub required: bool,
    pub kind: FormFieldKind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum QuestionFocus {
    Options,
    Other,
    Note,
}

#[derive(Clone)]
pub(crate) enum QuestionKind {
    SingleChoice {
        options: Vec<FormChoiceView>,
        chosen: Option<usize>,
    },
    MultiChoice {
        options: Vec<FormChoiceView>,
        checked: Vec<bool>,
    },
    Text(TextInput),
    Number {
        text: TextInput,
        integer: bool,
    },
    Boolean(bool),
}

#[derive(Clone)]
pub(crate) struct QuestionItem {
    pub key: String,
    pub label: String,
    pub description: Option<String>,
    pub required: bool,
    pub kind: QuestionKind,
    pub cursor: usize,
    pub other_key: Option<String>,
    pub other_input: TextInput,
    pub note_key: Option<String>,
    pub note_input: TextInput,
}

impl QuestionItem {
    pub(crate) fn option_count(&self) -> usize {
        match &self.kind {
            QuestionKind::SingleChoice { options, .. }
            | QuestionKind::MultiChoice { options, .. } => options.len(),
            _ => 0,
        }
    }

    pub(crate) fn other_row_index(&self) -> Option<usize> {
        (self.option_count() > 0 && self.other_key.is_some()).then_some(self.option_count())
    }

    pub(crate) fn done_row_index(&self) -> Option<usize> {
        matches!(self.kind, QuestionKind::MultiChoice { .. })
            .then_some(self.option_count() + usize::from(self.other_key.is_some()))
    }

    pub(crate) fn row_count(&self) -> usize {
        let base = self.option_count();
        if base == 0 {
            0
        } else {
            base + usize::from(self.other_key.is_some())
                + usize::from(matches!(self.kind, QuestionKind::MultiChoice { .. }))
        }
    }

    pub(crate) fn trimmed_other(&self) -> Option<String> {
        let trimmed = self.other_input.value().trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    }

    pub(crate) fn trimmed_note(&self) -> Option<String> {
        let trimmed = self.note_input.value().trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    }

    pub(crate) fn is_answered(&self) -> bool {
        match &self.kind {
            QuestionKind::SingleChoice { options, chosen } => match *chosen {
                Some(idx) if idx < options.len() => true,
                Some(idx) if self.other_row_index() == Some(idx) => self.trimmed_other().is_some(),
                _ => self.trimmed_other().is_some(),
            },
            QuestionKind::MultiChoice { checked, .. } => {
                checked.iter().any(|&v| v) || self.trimmed_other().is_some()
            }
            QuestionKind::Text(input) | QuestionKind::Number { text: input, .. } => {
                !input.value().trim().is_empty()
            }
            QuestionKind::Boolean(_) => true,
        }
    }

    pub(crate) fn summary_text(&self) -> String {
        let mut base = match &self.kind {
            QuestionKind::SingleChoice { options, chosen } => chosen
                .and_then(|idx| options.get(idx))
                .map(|option| option.label.clone())
                .or_else(|| self.trimmed_other())
                .unwrap_or_else(|| t!(app::UNANSWERED).into_owned()),
            QuestionKind::MultiChoice { options, checked } => {
                let mut picked: Vec<String> = options
                    .iter()
                    .zip(checked)
                    .filter(|&(_, &on)| on)
                    .map(|(opt, _)| opt.label.clone())
                    .collect();
                if let Some(other) = self.trimmed_other() {
                    picked.push(other);
                }
                if picked.is_empty() {
                    t!(app::UNANSWERED).into_owned()
                } else {
                    picked.join(", ")
                }
            }
            QuestionKind::Text(input) | QuestionKind::Number { text: input, .. } => {
                let trimmed = input.value().trim();
                if trimmed.is_empty() {
                    t!(app::UNANSWERED).into_owned()
                } else {
                    trimmed.to_owned()
                }
            }
            QuestionKind::Boolean(value) => if *value {
                t!(app::BOOL_TRUE)
            } else {
                t!(app::BOOL_FALSE)
            }
            .into_owned(),
        };
        if let Some(note) = self.trimmed_note() {
            base.push_str(&t!(app::NOTE_INLINE, note = note));
        }
        base
    }
}

#[derive(Clone)]
pub(crate) struct QuestionForm {
    pub items: Vec<QuestionItem>,
    pub current: usize,
    pub focus: QuestionFocus,
    pub review_selected: usize,
    pub scroll: usize,
    pub follow_focus: bool,
}

impl QuestionForm {
    pub(crate) fn hide_submit_tab(&self) -> bool {
        matches!(
            self.items.as_slice(),
            [QuestionItem {
                kind: QuestionKind::SingleChoice { .. },
                ..
            }]
        )
    }

    pub(crate) fn tab_count(&self) -> usize {
        if self.hide_submit_tab() {
            1
        } else {
            self.items.len() + 1
        }
    }

    pub(crate) fn is_in_review(&self) -> bool {
        !self.hide_submit_tab() && self.current >= self.items.len()
    }

    pub(crate) fn current_item(&self) -> Option<&QuestionItem> {
        (!self.is_in_review())
            .then(|| self.items.get(self.current))
            .flatten()
    }

    pub(crate) fn current_item_mut(&mut self) -> Option<&mut QuestionItem> {
        if self.is_in_review() {
            None
        } else {
            self.items.get_mut(self.current)
        }
    }

    pub(crate) fn is_editing_text(&self) -> bool {
        if self.is_in_review() {
            return false;
        }
        if matches!(self.focus, QuestionFocus::Other | QuestionFocus::Note) {
            return true;
        }
        self.current_item().is_some_and(|item| {
            matches!(
                item.kind,
                QuestionKind::Text(_) | QuestionKind::Number { .. }
            )
        })
    }

    pub(crate) fn go_to_tab(&mut self, idx: usize) {
        let max_tab = self.tab_count().saturating_sub(1);
        self.current = idx.min(max_tab);
        self.scroll = 0;
        self.follow_focus = true;
        self.focus = QuestionFocus::Options;
        if self.is_in_review() {
            self.review_selected = self.items.len();
        }
    }

    pub(crate) fn advance_tab(&mut self) {
        let next = (self.current + 1).min(self.tab_count().saturating_sub(1));
        self.go_to_tab(next);
    }

    pub(crate) fn prev_tab(&mut self) {
        self.go_to_tab(self.current.saturating_sub(1));
    }

    pub(crate) fn next_tab(&mut self) {
        self.advance_tab();
    }
}

#[derive(Clone)]
pub(crate) enum FormLayout {
    Questions(QuestionForm),
    CompactFields,
    RawJson,
}

#[derive(Clone)]
pub(crate) struct FormState {
    pub decision_id: Uuid,
    pub message: String,
    pub layout: FormLayout,
    pub fields: Vec<FormField>,
    pub selected: usize,
    pub raw_json: TextInput,
    pub error: String,
    pub confirm_cancel: bool,
    pub resolving: bool,
    pub opened_at: Instant,
}

impl FormState {
    pub(crate) fn in_grace(&self) -> bool {
        self.opened_at.elapsed() < Duration::from_millis(FORM_GRACE_MS)
    }

    pub(crate) fn from_view(view: &FormView) -> Self {
        let mut needs_raw_json = false;
        let mut default_content = Map::new();
        let fields: Vec<FormField> = view
            .fields
            .iter()
            .map(|field| {
                let label = field.title.clone().unwrap_or_else(|| field.name.clone());
                if let Some(default) = &field.default {
                    default_content.insert(field.name.clone(), default.clone());
                }
                let kind = build_compact_kind(field, &mut needs_raw_json);
                FormField {
                    key: field.name.clone(),
                    label,
                    required: field.required,
                    kind,
                }
            })
            .collect();
        let initial_raw = if default_content.is_empty() {
            "{}".to_owned()
        } else {
            serde_json::to_string(&Value::Object(default_content))
                .unwrap_or_else(|_| "{}".to_owned())
        };
        let layout = if fields.is_empty() || needs_raw_json {
            FormLayout::RawJson
        } else if should_use_question_layout(&view.fields) {
            FormLayout::Questions(build_question_form(&view.fields))
        } else {
            FormLayout::CompactFields
        };
        Self {
            decision_id: view.card.decision_id,
            message: view.card.message.clone(),
            layout,
            fields,
            selected: 0,
            raw_json: TextInput::new(initial_raw),
            error: String::new(),
            confirm_cancel: false,
            resolving: false,
            opened_at: Instant::now(),
        }
    }

    pub(crate) fn from_card(card: &ElicitationCard) -> Self {
        Self {
            decision_id: card.decision_id,
            message: card.message.clone(),
            layout: FormLayout::RawJson,
            fields: Vec::new(),
            selected: 0,
            raw_json: TextInput::new("{}"),
            error: String::new(),
            confirm_cancel: false,
            resolving: false,
            opened_at: Instant::now(),
        }
    }

    pub(crate) fn build_answer(
        &self,
    ) -> Result<
        (
            Map<String, Value>,
            Vec<acpc_protocol::elicitation::FormNote>,
        ),
        String,
    > {
        match &self.layout {
            FormLayout::RawJson => {
                serde_json::from_str::<Map<String, Value>>(self.raw_json.value())
                    .map(|content| (content, Vec::new()))
                    .map_err(|_| t!(app::FORM_INVALID_JSON).into_owned())
            }
            FormLayout::CompactFields => {
                build_compact_answer(&self.fields).map(|content| (content, Vec::new()))
            }
            FormLayout::Questions(qform) => build_question_answer(qform),
        }
    }
}
