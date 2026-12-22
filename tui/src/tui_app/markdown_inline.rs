use ratatui::style::{Modifier, Style};
use ratatui::text::Span;
use unicode_segmentation::UnicodeSegmentation;

use crate::tui_app::selection::grapheme_width;
use crate::tui_app::theme::{code_color, surface_bg, tool_color};

#[derive(Clone, Copy)]
pub struct InlineAtom<'a> {
    pub text: &'a str,
    pub byte: usize,
    pub width: usize,
    pub style: Style,
}

pub(crate) type WrappedAtoms<'a> = (Vec<InlineAtom<'a>>, Option<&'static str>);

pub(crate) fn atom_spans<'a>(
    atoms: &'a [InlineAtom<'a>],
) -> impl Iterator<Item = Span<'static>> + 'a {
    atoms
        .chunk_by(|left, right| left.style == right.style)
        .map(|run| {
            let content: String = run.iter().map(|atom| atom.text).collect();
            Span::styled(content, run[0].style)
        })
}

fn push_atom_run<'a>(
    atoms: &mut Vec<InlineAtom<'a>>,
    text: &'a str,
    chars: &[(usize, char)],
    start: usize,
    end: usize,
    style: Style,
) {
    if start >= end {
        return;
    }
    let from = chars[start].0;
    let to = chars.get(end).map_or(text.len(), |(offset, _)| *offset);
    atoms.extend(
        text[from..to]
            .grapheme_indices(true)
            .map(|(offset, grapheme)| InlineAtom {
                text: grapheme,
                byte: from + offset,
                width: grapheme_width(grapheme),
                style,
            }),
    );
}

pub fn parse_inline_atoms(text: &str, base: Style) -> Vec<InlineAtom<'_>> {
    let mut atoms = Vec::new();
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].1 == '`'
            && let Some(end) = find_char(&chars, i + 1, '`')
        {
            push_atom_run(
                &mut atoms,
                text,
                &chars,
                i + 1,
                end,
                Style::default().fg(code_color()).bg(surface_bg()),
            );
            i = end + 1;
            continue;
        }
        if i + 1 < chars.len()
            && chars[i].1 == '*'
            && chars[i + 1].1 == '*'
            && let Some(end) = find_double(&chars, i + 2, '*')
        {
            push_atom_run(
                &mut atoms,
                text,
                &chars,
                i + 2,
                end,
                base.add_modifier(Modifier::BOLD),
            );
            i = end + 2;
            continue;
        }
        if chars[i].1 == '*'
            && i + 1 < chars.len()
            && chars[i + 1].1 != ' '
            && let Some(end) = find_char(&chars, i + 1, '*')
        {
            push_atom_run(
                &mut atoms,
                text,
                &chars,
                i + 1,
                end,
                base.add_modifier(Modifier::ITALIC),
            );
            i = end + 1;
            continue;
        }
        if chars[i].1 == '['
            && let Some(close_bracket) = find_char(&chars, i + 1, ']')
            && close_bracket + 1 < chars.len()
            && chars[close_bracket + 1].1 == '('
            && let Some(close_paren) = find_balanced_paren(&chars, close_bracket + 2)
        {
            push_atom_run(
                &mut atoms,
                text,
                &chars,
                i + 1,
                close_bracket,
                Style::default()
                    .fg(tool_color())
                    .add_modifier(Modifier::UNDERLINED),
            );
            i = close_paren + 1;
            continue;
        }
        let end = chars[i + 1..]
            .iter()
            .position(|(_, ch)| matches!(ch, '`' | '*' | '['))
            .map_or(chars.len(), |offset| i + 1 + offset);
        push_atom_run(&mut atoms, text, &chars, i, end, base);
        i = end;
    }
    atoms
}

pub fn wrap_atoms<'a>(atoms: &[InlineAtom<'a>], max_width: usize) -> Vec<WrappedAtoms<'a>> {
    if atoms.is_empty() {
        return Vec::new();
    }
    let mut rows = Vec::new();
    let mut current: Vec<InlineAtom<'_>> = Vec::new();
    let mut used = 0usize;
    let mut pending_join: Option<&'static str> = None;
    let mut idx = 0usize;
    while idx < atoms.len() {
        let atom = atoms[idx];
        if used + atom.width > max_width && !current.is_empty() {
            if atom.text != " "
                && let Some(space_idx) = current.iter().rposition(|tail| tail.text == " ")
                && space_idx + 1 < current.len()
            {
                let overflow: Vec<InlineAtom<'_>> = current.split_off(space_idx + 1);
                current.truncate(space_idx);
                rows.push((std::mem::take(&mut current), pending_join));
                pending_join = Some(" ");
                current = overflow;
                used = current.iter().map(|tail| tail.width).sum();
                continue;
            }
            rows.push((std::mem::take(&mut current), pending_join));
            used = 0;
            if atom.text == " " {
                pending_join = Some(" ");
                idx += 1;
                continue;
            }
            pending_join = Some("");
        }
        if atom.text == " " && current.is_empty() {
            idx += 1;
            continue;
        }
        current.push(atom);
        used += atom.width;
        idx += 1;
    }
    if !current.is_empty() {
        rows.push((current, pending_join));
    }
    rows
}

pub fn find_balanced_paren(chars: &[(usize, char)], start: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (idx, (_, ch)) in chars.iter().enumerate().skip(start) {
        match ch {
            '(' => depth += 1,
            ')' if depth == 0 => return Some(idx),
            ')' => depth = depth.saturating_sub(1),
            ' ' | '\t' if depth == 0 => return None,
            _ => {}
        }
    }
    None
}

pub fn find_char(chars: &[(usize, char)], start: usize, target: char) -> Option<usize> {
    (start..chars.len()).find(|&idx| chars[idx].1 == target)
}

pub fn find_double(chars: &[(usize, char)], start: usize, target: char) -> Option<usize> {
    (start..chars.len().saturating_sub(1))
        .find(|&idx| chars[idx].1 == target && chars[idx + 1].1 == target)
}
