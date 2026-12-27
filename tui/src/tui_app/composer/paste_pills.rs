use std::sync::Arc;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::selection::cell_width;
use crate::tui_app::word_boundary::{FIRST_PILL, is_pill};

const MAX_INLINE_LINES: usize = 10;
const MAX_INLINE_CHARS: usize = 1000;

#[derive(Clone, Debug)]
struct PastedText {
    label: String,
    content: Arc<str>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct PastePills {
    pasted: Vec<PastedText>,
}

impl PastePills {
    pub(super) fn pill_for(&mut self, text: &str) -> Option<char> {
        if !is_long(text) && !text.chars().any(is_pill) {
            return None;
        }
        let pill = u32::try_from(self.pasted.len())
            .ok()
            .and_then(|index| char::from_u32(u32::from(FIRST_PILL) + index))?;
        self.pasted.push(PastedText {
            label: label_of(text),
            content: Arc::from(text),
        });
        Some(pill)
    }

    pub(super) fn label(&self, character: char) -> Option<&str> {
        self.pasted_as(character)
            .map(|pasted| pasted.label.as_str())
    }

    pub(super) fn width_of(&self, character: char) -> usize {
        self.label(character).map_or_else(
            || cell_width(character),
            |label| label.chars().map(cell_width).sum(),
        )
    }

    pub(super) fn expand(&self, text: &str) -> String {
        text.chars()
            .fold(String::with_capacity(text.len()), |mut whole, character| {
                match self.pasted_as(character) {
                    Some(pasted) => whole.push_str(&pasted.content),
                    None => whole.push(character),
                }
                whole
            })
    }

    pub(super) fn clear(&mut self) {
        self.pasted.clear();
    }

    fn pasted_as(&self, character: char) -> Option<&PastedText> {
        u32::from(character)
            .checked_sub(u32::from(FIRST_PILL))
            .and_then(|index| self.pasted.get(index as usize))
    }
}

fn is_long(text: &str) -> bool {
    text.lines().count() > MAX_INLINE_LINES || text.chars().count() > MAX_INLINE_CHARS
}

fn label_of(text: &str) -> String {
    match text.lines().count() {
        0 | 1 => t!(app::PASTED_CHARS, count = text.chars().count()).into_owned(),
        lines => t!(app::PASTED_LINES, count = lines).into_owned(),
    }
}
