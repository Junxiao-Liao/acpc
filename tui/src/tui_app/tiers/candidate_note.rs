use acpc_core::MAX_NOTE_CHARACTERS;
use crossterm::event::{KeyCode, KeyEvent};
use rust_i18n::t;

use super::tiers_assignments_render::nested_label;
use super::tiers_rows::{FieldValue, InputCounter, TiersRows};
use super::tiers_state::{CandidateSlot, NoteEdit, TiersRow, TiersScreen};
use crate::strings::tiers;
use crate::tui_app::text_input::TextInput;

impl TiersScreen {
    pub(super) fn note(&self, slot: CandidateSlot) -> &str {
        self.draft
            .candidate(slot)
            .and_then(|candidate| candidate.note.as_deref())
            .unwrap_or_default()
    }

    pub(super) fn edited_note(&self, slot: CandidateSlot) -> Option<&TextInput> {
        self.note_edit
            .as_ref()
            .filter(|edit| edit.slot == slot && self.focused == TiersRow::Note(slot))
            .map(|edit| &edit.input)
    }

    pub(crate) fn edits_note(&self) -> bool {
        matches!(self.focused, TiersRow::Note(slot) if self.edited_note(slot).is_some())
    }

    pub(super) fn edit_note(&mut self, slot: CandidateSlot) {
        if self.edited_note(slot).is_none() {
            self.note_edit = Some(NoteEdit {
                slot,
                input: TextInput::new(self.note(slot)),
                before: self.draft.candidate(slot).and_then(|one| one.note.clone()),
            });
        }
    }

    pub(super) fn undo_note_edit(&mut self) -> bool {
        if !self.edits_note() {
            return false;
        }
        if let Some(edit) = self.note_edit.take()
            && let Some(candidate) = self.draft.candidate_mut(edit.slot)
        {
            candidate.note = edit.before;
        }
        true
    }

    pub(super) fn handle_note_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Enter => self.note_edit = None,
            KeyCode::Up => {
                self.note_edit = None;
                self.move_focus(-1);
            }
            KeyCode::Down => {
                self.note_edit = None;
                self.move_focus(1);
            }
            _ => self.change_note(|input| {
                input.handle_key(key);
            }),
        }
    }

    pub(crate) fn paste_into_note(&mut self, text: &str) {
        if self.edits_note() {
            self.change_note(|input| input.insert_str(text));
        }
    }

    fn change_note(&mut self, change: impl FnOnce(&mut TextInput)) {
        let Some(edit) = self.note_edit.as_mut() else {
            return;
        };
        let mut changed = edit.input.clone();
        change(&mut changed);
        if changed.value().chars().count() > MAX_NOTE_CHARACTERS {
            return;
        }
        edit.input = changed;
        let note = Some(edit.input.value().to_owned()).filter(|note| !note.trim().is_empty());
        if let Some(candidate) = self.draft.candidate_mut(edit.slot) {
            candidate.note = note;
        }
    }
}

pub(super) fn render_note(rows: &mut TiersRows<'_>, slot: CandidateSlot, depth: usize) {
    let screen = rows.screen;
    let label = nested_label(&t!(tiers::FIELD_NOTE), depth);
    let example = t!(tiers::NOTE_EXAMPLE);
    match screen.edited_note(slot) {
        Some(input) => {
            let count = input.value().chars().count();
            let counter = t!(tiers::NOTE_COUNT, count = count, max = MAX_NOTE_CHARACTERS);
            rows.push_input_with_counter(
                TiersRow::Note(slot),
                &label,
                InputCounter {
                    input,
                    placeholder: &example,
                    counter: &counter,
                    count,
                    max: MAX_NOTE_CHARACTERS,
                },
            );
        }
        None => rows.push_text_field(
            TiersRow::Note(slot),
            &label,
            &FieldValue::or_fallback(screen.note(slot), example),
        ),
    }
}
