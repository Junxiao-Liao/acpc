pub(crate) const FIRST_PILL: char = '\u{100000}';

pub(crate) fn is_pill(character: char) -> bool {
    character >= FIRST_PILL
}

pub(crate) fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

pub(crate) fn boundary_left(text: &str, cursor: usize) -> usize {
    let before = text[..cursor].trim_end();
    before.chars().next_back().map_or(0, |last| {
        before[..before.len() - last.len_utf8()]
            .trim_end_matches(|ch: char| continues_run(last, ch))
            .len()
    })
}

pub(crate) fn boundary_right(text: &str, cursor: usize) -> usize {
    let after = &text[cursor..];
    let after_run = after.chars().next().map_or(after, |first| {
        if first.is_whitespace() {
            after
        } else {
            after[first.len_utf8()..].trim_start_matches(|ch: char| continues_run(first, ch))
        }
    });
    text.len() - after_run.trim_start().len()
}

fn continues_run(run: char, ch: char) -> bool {
    !ch.is_whitespace() && !is_pill(run) && !is_pill(ch) && is_word_char(ch) == is_word_char(run)
}
