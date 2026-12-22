use ratatui::style::{Modifier, Style};

use crate::tui_app::selection::cell_width;
use crate::tui_app::theme::{code_color, surface_bg, tool_color};

#[derive(Clone, Copy)]
pub struct InlineAtom {
    pub ch: char,
    pub byte: usize,
    pub width: usize,
    pub style: Style,
}

pub fn atom_width(ch: char) -> usize {
    cell_width(ch)
}

pub fn push_atom_run(atoms: &mut Vec<InlineAtom>, chars: &[(usize, char)], style: Style) {
    for (byte, ch) in chars {
        atoms.push(InlineAtom {
            ch: *ch,
            byte: *byte,
            width: atom_width(*ch),
            style,
        });
    }
}

pub fn parse_inline_atoms(text: &str, base: Style) -> Vec<InlineAtom> {
    let mut atoms = Vec::new();
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].1 == '`'
            && let Some(end) = find_char(&chars, i + 1, '`')
        {
            push_atom_run(
                &mut atoms,
                &chars[i + 1..end],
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
                &chars[i + 2..end],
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
                &chars[i + 1..end],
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
                &chars[i + 1..close_bracket],
                Style::default()
                    .fg(tool_color())
                    .add_modifier(Modifier::UNDERLINED),
            );
            i = close_paren + 1;
            continue;
        }
        atoms.push(InlineAtom {
            ch: chars[i].1,
            byte: chars[i].0,
            width: atom_width(chars[i].1),
            style: base,
        });
        i += 1;
    }
    atoms
}

pub fn wrap_atoms(
    atoms: &[InlineAtom],
    max_width: usize,
) -> Vec<(Vec<InlineAtom>, Option<&'static str>)> {
    if atoms.is_empty() {
        return Vec::new();
    }
    let mut rows: Vec<(Vec<InlineAtom>, Option<&'static str>)> = Vec::new();
    let mut current: Vec<InlineAtom> = Vec::new();
    let mut used = 0usize;
    let mut pending_join: Option<&'static str> = None;
    let mut idx = 0usize;
    while idx < atoms.len() {
        let atom = atoms[idx];
        if used + atom.width > max_width && !current.is_empty() {
            if atom.ch != ' '
                && let Some(space_idx) = current.iter().rposition(|tail| tail.ch == ' ')
                && space_idx + 1 < current.len()
            {
                let overflow: Vec<InlineAtom> = current.split_off(space_idx + 1);
                current.truncate(space_idx);
                rows.push((std::mem::take(&mut current), pending_join));
                pending_join = Some(" ");
                current = overflow;
                used = current.iter().map(|tail| tail.width).sum();
                continue;
            }
            rows.push((std::mem::take(&mut current), pending_join));
            used = 0;
            if atom.ch == ' ' {
                pending_join = Some(" ");
                idx += 1;
                continue;
            }
            pending_join = Some("");
        }
        if atom.ch == ' ' && current.is_empty() {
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
