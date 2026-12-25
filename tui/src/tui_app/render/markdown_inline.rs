use ratatui::style::Style;
use ratatui::text::Span;
use unicode_segmentation::UnicodeSegmentation;

use crate::tui_app::selection::grapheme_width;

#[derive(Clone)]
pub(crate) struct InlineAtom {
    pub text: String,
    pub width: usize,
    pub style: Style,
}

impl InlineAtom {
    pub(crate) fn new(text: &str, style: Style) -> Vec<Self> {
        text.graphemes(true)
            .map(|grapheme| Self {
                text: grapheme.to_owned(),
                width: grapheme_width(grapheme),
                style,
            })
            .collect()
    }
}

pub(crate) type WrappedAtoms = (Vec<InlineAtom>, Option<&'static str>);

pub(crate) fn atom_spans<'a>(atoms: &'a [InlineAtom]) -> impl Iterator<Item = Span<'static>> + 'a {
    atoms
        .chunk_by(|left, right| left.style == right.style)
        .filter_map(|run| {
            let style = run.first()?.style;
            let content: String = run.iter().map(|atom| atom.text.as_str()).collect();
            Some(Span::styled(content, style))
        })
}

pub(crate) fn wrap_atoms(atoms: &[InlineAtom], max_width: usize) -> Vec<WrappedAtoms> {
    atoms
        .split(|atom| atom.text == "\n")
        .flat_map(|line| wrap_line(line, max_width))
        .collect()
}

fn wrap_line(atoms: &[InlineAtom], max_width: usize) -> Vec<WrappedAtoms> {
    let mut rows = Vec::new();
    let mut current: Vec<InlineAtom> = Vec::new();
    let mut used = 0usize;
    let mut pending_join: Option<&'static str> = None;
    let mut idx = 0usize;
    while let Some(atom) = atoms.get(idx).cloned() {
        if used + atom.width > max_width && !current.is_empty() {
            if atom.text != " "
                && let Some(space_idx) = current.iter().rposition(|tail| tail.text == " ")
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
        used += atom.width;
        current.push(atom);
        idx += 1;
    }
    if !current.is_empty() {
        rows.push((current, pending_join));
    }
    rows
}
