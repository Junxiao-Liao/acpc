use acpc_core::approvals::FormChoiceView;
use rust_i18n::t;

use crate::strings::forms;
use crate::tui_app::text_input::TextInput;

const YES_ROW: usize = 0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum QuestionFocus {
    Options,
    Other,
    Note,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum QuestionRow {
    Option(usize),
    Other,
    Next,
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
    Boolean(Option<bool>),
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
    fn option_count(&self) -> usize {
        match &self.kind {
            QuestionKind::SingleChoice { options, .. }
            | QuestionKind::MultiChoice { options, .. } => options.len(),
            QuestionKind::Boolean(_) => 2,
            QuestionKind::Text(_) | QuestionKind::Number { .. } => 0,
        }
    }

    pub(crate) fn other_row(&self) -> Option<usize> {
        let options = self.option_count();
        (options > 0 && self.other_key.is_some()).then_some(options)
    }

    pub(crate) fn next_row(&self) -> Option<usize> {
        matches!(self.kind, QuestionKind::MultiChoice { .. })
            .then_some(self.option_count() + usize::from(self.other_key.is_some()))
    }

    pub(crate) fn row_count(&self) -> usize {
        self.option_count()
            + usize::from(self.other_row().is_some())
            + usize::from(self.next_row().is_some())
    }

    pub(crate) fn row(&self, index: usize) -> Option<QuestionRow> {
        if index < self.option_count() {
            Some(QuestionRow::Option(index))
        } else if self.other_row() == Some(index) {
            Some(QuestionRow::Other)
        } else {
            (self.next_row() == Some(index)).then_some(QuestionRow::Next)
        }
    }

    pub(crate) fn is_choice(&self) -> bool {
        self.option_count() > 0
    }

    pub(crate) fn trimmed_other(&self) -> Option<String> {
        trimmed(&self.other_input)
    }

    pub(crate) fn trimmed_note(&self) -> Option<String> {
        trimmed(&self.note_input)
    }

    pub(crate) fn option_is_chosen(&self, index: usize) -> bool {
        match &self.kind {
            QuestionKind::SingleChoice { chosen, .. } => *chosen == Some(index),
            QuestionKind::MultiChoice { checked, .. } => {
                checked.get(index).copied().unwrap_or(false)
            }
            QuestionKind::Boolean(answer) => *answer == Some(index == YES_ROW),
            QuestionKind::Text(_) | QuestionKind::Number { .. } => false,
        }
    }

    pub(crate) fn own_answer(&self) -> Option<String> {
        let an_option_is_chosen = matches!(self.kind, QuestionKind::SingleChoice { .. })
            && (0..self.option_count()).any(|index| self.option_is_chosen(index));
        self.trimmed_other().filter(|_| !an_option_is_chosen)
    }

    pub(crate) fn is_answered(&self) -> bool {
        self.answer_text().is_some()
    }

    pub(crate) fn summary_text(&self) -> String {
        let answer = self
            .answer_text()
            .unwrap_or_else(|| t!(forms::UNANSWERED).into_owned());
        match self.trimmed_note() {
            Some(note) => format!("{answer}{}", t!(forms::SUMMARY_NOTE, note = note)),
            None => answer,
        }
    }

    fn answer_text(&self) -> Option<String> {
        match &self.kind {
            QuestionKind::SingleChoice { options, .. }
            | QuestionKind::MultiChoice { options, .. } => {
                let answers = options
                    .iter()
                    .enumerate()
                    .filter(|(index, _)| self.option_is_chosen(*index))
                    .map(|(_, option)| option.label.clone())
                    .chain(self.own_answer())
                    .collect::<Vec<_>>();
                (!answers.is_empty()).then(|| answers.join(", "))
            }
            QuestionKind::Text(input) | QuestionKind::Number { text: input, .. } => trimmed(input),
            QuestionKind::Boolean(answer) => answer.map(|answer| yes_or_no(answer).into_owned()),
        }
    }

    fn choose_option(&mut self, index: usize) {
        match &mut self.kind {
            QuestionKind::SingleChoice { chosen, .. } => *chosen = Some(index),
            QuestionKind::MultiChoice { checked, .. } => {
                if let Some(slot) = checked.get_mut(index) {
                    *slot = !*slot;
                }
            }
            QuestionKind::Boolean(answer) => *answer = Some(index == YES_ROW),
            QuestionKind::Text(_) | QuestionKind::Number { .. } => {}
        }
    }
}

fn trimmed(input: &TextInput) -> Option<String> {
    let text = input.value().trim();
    (!text.is_empty()).then(|| text.to_owned())
}

pub(crate) fn yes_or_no(answer: bool) -> std::borrow::Cow<'static, str> {
    if answer {
        t!(forms::YES)
    } else {
        t!(forms::NO)
    }
}

#[derive(Clone)]
pub(crate) struct QuestionForm {
    pub items: Vec<QuestionItem>,
    pub current: usize,
    pub focus: QuestionFocus,
    pub review_selected: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FormAction {
    Submit,
    Decline,
    Cancel,
}

impl QuestionForm {
    pub(crate) fn new(items: Vec<QuestionItem>) -> Self {
        Self {
            items,
            current: 0,
            focus: QuestionFocus::Options,
            review_selected: 0,
        }
    }

    pub(crate) fn has_one_question(&self) -> bool {
        self.items.len() == 1
    }

    pub(crate) fn is_in_review(&self) -> bool {
        self.current >= self.items.len()
    }

    pub(crate) fn current_item(&self) -> Option<&QuestionItem> {
        self.items.get(self.current)
    }

    fn current_item_mut(&mut self) -> Option<&mut QuestionItem> {
        self.items.get_mut(self.current)
    }

    pub(crate) fn go_to_tab(&mut self, index: usize) {
        let last_tab = if self.has_one_question() {
            0
        } else {
            self.items.len()
        };
        self.current = index.min(last_tab);
        self.focus = QuestionFocus::Options;
        self.review_selected = self.items.len();
    }

    pub(crate) fn previous_tab(&mut self) {
        self.go_to_tab(self.current.saturating_sub(1));
    }

    pub(crate) fn next_tab(&mut self) {
        self.go_to_tab(self.current + 1);
    }

    pub(crate) fn move_to(&mut self, row: usize) {
        self.focus = QuestionFocus::Options;
        if let Some(item) = self.current_item_mut() {
            item.cursor = row.min(item.row_count().saturating_sub(1));
        }
    }

    pub(crate) fn move_up(&mut self) {
        let row = self.current_item().map_or(0, |item| match self.focus {
            QuestionFocus::Note => item.row_count().saturating_sub(1),
            _ => item.cursor.saturating_sub(1),
        });
        self.move_to(row);
    }

    pub(crate) fn move_down(&mut self) {
        let next_row = self
            .current_item()
            .filter(|_| self.focus != QuestionFocus::Note)
            .map(|item| item.cursor + 1)
            .filter(|row| {
                self.current_item()
                    .is_some_and(|item| *row < item.row_count())
            });
        match next_row {
            Some(row) => self.move_to(row),
            None => self.focus = QuestionFocus::Note,
        }
    }

    pub(crate) fn edited_text(&mut self) -> Option<&mut TextInput> {
        let focus = self.focus;
        let item = self.current_item_mut()?;
        match (focus, &mut item.kind) {
            (QuestionFocus::Other, _) => Some(&mut item.other_input),
            (QuestionFocus::Note, _) => Some(&mut item.note_input),
            (
                QuestionFocus::Options,
                QuestionKind::Text(input) | QuestionKind::Number { text: input, .. },
            ) => Some(input),
            _ => None,
        }
    }

    pub(crate) fn edits_a_number(&self) -> bool {
        self.focus == QuestionFocus::Options
            && self
                .current_item()
                .is_some_and(|item| matches!(item.kind, QuestionKind::Number { .. }))
    }

    pub(crate) fn mark_option_under_cursor(&mut self) {
        if let Some(item) = self.current_item_mut()
            && let Some(QuestionRow::Option(index)) = item.row(item.cursor)
        {
            item.choose_option(index);
        }
    }

    pub(crate) fn confirm(&mut self) -> Option<FormAction> {
        match self.focus {
            QuestionFocus::Note => {
                self.focus = QuestionFocus::Options;
                None
            }
            QuestionFocus::Other => {
                self.focus = QuestionFocus::Options;
                let item = self
                    .current_item_mut()
                    .filter(|item| item.trimmed_other().is_some())?;
                if let QuestionKind::SingleChoice { chosen, .. } = &mut item.kind {
                    *chosen = None;
                }
                self.finish_question()
            }
            QuestionFocus::Options => match self.current_item()? {
                item if item.is_choice() => self.activate_row(item.cursor),
                _ => self.finish_question(),
            },
        }
    }

    pub(crate) fn activate_row(&mut self, index: usize) -> Option<FormAction> {
        self.focus = QuestionFocus::Options;
        let item = self.current_item_mut()?;
        let row = item.row(index)?;
        item.cursor = index;
        match row {
            QuestionRow::Option(option) => {
                item.choose_option(option);
                match item.kind {
                    QuestionKind::MultiChoice { .. } => None,
                    _ => self.finish_question(),
                }
            }
            QuestionRow::Other => {
                self.focus = QuestionFocus::Other;
                None
            }
            QuestionRow::Next => self.finish_question(),
        }
    }

    fn finish_question(&mut self) -> Option<FormAction> {
        if self.has_one_question() {
            return Some(FormAction::Submit);
        }
        self.next_tab();
        None
    }
}
