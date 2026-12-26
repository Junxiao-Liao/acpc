use std::borrow::Cow;

pub fn spell_out_hidden_characters(text: &str) -> String {
    let mut shown = String::with_capacity(text.len());
    let mut after_ascii = true;
    for character in text.chars() {
        match character {
            '\n' => shown.push('\n'),
            '\t' => shown.push_str("    "),
            ' ' | '\u{3000}' => shown.push(character),
            hidden if is_hidden(hidden, after_ascii) || looks_like_a_space(hidden) => {
                shown.extend(hidden.escape_default());
            }
            visible => shown.push(visible),
        }
        after_ascii = character.is_ascii();
    }
    shown
}

pub fn remove_hidden_characters(text: &str) -> Cow<'_, str> {
    let is_plain =
        |character: char| character == '\n' || character == '\t' || !character.is_control();
    if text.is_ascii() && text.chars().all(is_plain) {
        return Cow::Borrowed(text);
    }
    let mut after_ascii = false;
    text.chars()
        .filter(|character| {
            let stays = matches!(character, '\n' | '\t') || !is_hidden(*character, after_ascii);
            after_ascii = character.is_ascii();
            stays
        })
        .collect::<String>()
        .into()
}

fn is_hidden(character: char, after_ascii: bool) -> bool {
    match character {
        '\u{200c}' | '\u{200d}' | '\u{fe0e}' | '\u{fe0f}' => after_ascii,
        _ => character.is_control() || has_no_width(character),
    }
}

fn looks_like_a_space(character: char) -> bool {
    character.is_whitespace()
        || matches!(
            character,
            '\u{115f}'..='\u{1160}' | '\u{2800}' | '\u{3164}' | '\u{ffa0}'
        )
}

fn has_no_width(character: char) -> bool {
    matches!(
        character,
        '\u{ad}'
            | '\u{34f}'
            | '\u{61c}'
            | '\u{17b4}'..='\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\u{fff0}'..='\u{fffb}'
            | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0000}'..='\u{e0fff}'
    )
}
