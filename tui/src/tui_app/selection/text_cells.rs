use unicode_segmentation::UnicodeSegmentation;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

pub(crate) fn cell_width(ch: char) -> usize {
    match ch {
        '\t' => 4,
        c if c.is_control() => 0,
        c => UnicodeWidthChar::width(c).unwrap_or(0),
    }
}

pub(crate) fn grapheme_width(grapheme: &str) -> usize {
    if grapheme == "\t" {
        4
    } else if grapheme.contains(char::is_control) {
        0
    } else {
        UnicodeWidthStr::width(grapheme)
    }
}

pub(crate) fn text_width(text: &str) -> usize {
    text.graphemes(true).map(grapheme_width).sum()
}

pub(crate) fn extend_source_map(map: &mut Vec<(usize, usize)>, text: &str, source_offset: usize) {
    let mut last_width = 0;
    for (offset, grapheme) in text.grapheme_indices(true) {
        let start = source_offset + offset;
        let end = start + grapheme.len();
        let width = grapheme_width(grapheme);
        if width == 0 {
            for (_, end_byte) in map.iter_mut().rev().take(last_width) {
                *end_byte = end;
            }
        } else {
            map.extend(std::iter::repeat_n((start, end), width));
            last_width = width;
        }
    }
}
