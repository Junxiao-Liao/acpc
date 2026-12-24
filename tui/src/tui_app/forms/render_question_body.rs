use acpc_core::approvals::FormChoiceView;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

use rust_i18n::t;

use super::render_form_body::{FormBodyCanvas, FormLine};
use crate::strings::app;
use crate::tui_app::form_state::{
    FormState, QuestionFocus, QuestionForm, QuestionItem, QuestionKind,
};
use crate::tui_app::markdown::wrap_source_plain;
use crate::tui_app::render_form_question_parts::{
    OptionLineSpec, padded_line, push_form_error_lines, push_form_message_lines, push_option_lines,
    push_other_row, question_focus_bg, question_kind_badge,
};
use crate::tui_app::text_input::TextInput;
use crate::tui_app::theme::{
    accent_color, accent_style, on_accent_color, surface_bg, text_faint_color, text_muted_style,
    text_strong_style,
};
use crate::tui_app::ui_chrome::{HitTarget, button_span};

type CursorPosition = Option<(u16, usize)>;

#[derive(Clone, Copy)]
struct QuestionView<'a> {
    item: &'a QuestionItem,
    focus: QuestionFocus,
    width: usize,
}

impl QuestionView<'_> {
    fn row_focused(&self, row: usize) -> bool {
        self.focus == QuestionFocus::Options && self.item.cursor == row
    }
}

pub(super) fn render_question_body(
    canvas: &mut FormBodyCanvas<'_, '_>,
    item: &QuestionItem,
    qform: &QuestionForm,
    form: &FormState,
) {
    let view = QuestionView {
        item,
        focus: qform.focus,
        width: canvas.width(),
    };
    let mut lines = Vec::new();
    push_form_message_lines(&mut lines, &form.message, view.width);
    push_form_error_lines(&mut lines, &form.error, view.width);
    push_question_heading(&mut lines, view);
    lines.push((Line::raw(""), None));
    let answer_cursor = push_answer_lines(&mut lines, view);
    lines.push((Line::raw(""), None));
    let cursor = push_note_line(&mut lines, view).or(answer_cursor);

    let focus_line = cursor
        .map(|(_, row)| row)
        .or_else(|| {
            lines.iter().position(|(_, target)| {
                matches!(target, Some(HitTarget::FormOption(idx)) if *idx == item.cursor)
            })
        })
        .unwrap_or(0);
    let scroll = canvas.render_scrolled_lines(lines, qform, focus_line);
    if let Some((column, row)) = cursor {
        place_cursor(canvas, column, row, scroll);
    }
}

fn place_cursor(canvas: &mut FormBodyCanvas<'_, '_>, column: u16, row: usize, scroll: usize) {
    let area = canvas.area;
    if row < scroll || row >= scroll + area.height as usize {
        return;
    }
    let x = area.x.saturating_add(column);
    if x < area.x.saturating_add(area.width) {
        let y = area.y + (row - scroll) as u16;
        canvas.frame.set_cursor_position((x, y));
    }
}

fn push_question_heading(lines: &mut Vec<FormLine>, view: QuestionView<'_>) {
    let QuestionView { item, width, .. } = view;
    let wrap_width = width.saturating_sub(4).max(12);
    let req = if item.required { " *" } else { "" };
    for chunk in wrap_source_plain(&format!("{}{req}", item.label), wrap_width) {
        lines.push((
            Line::from(Span::styled(
                format!("  {chunk}"),
                text_strong_style().add_modifier(Modifier::BOLD),
            )),
            None,
        ));
    }
    lines.push((
        Line::from(vec![
            Span::raw("  "),
            Span::styled(
                format!(" {} ", question_kind_badge(&item.kind)),
                Style::default()
                    .fg(on_accent_color())
                    .bg(accent_color())
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        None,
    ));
    if let Some(description) = &item.description {
        for chunk in wrap_source_plain(description, wrap_width) {
            lines.push((
                Line::from(Span::styled(format!("  {chunk}"), text_muted_style())),
                None,
            ));
        }
    }
}

fn push_answer_lines(lines: &mut Vec<FormLine>, view: QuestionView<'_>) -> CursorPosition {
    match &view.item.kind {
        QuestionKind::SingleChoice { options, chosen } => {
            push_choices(lines, view, options, ["●", "○"], |idx| {
                *chosen == Some(idx)
            });
            push_other_answer(lines, view, t!(app::FORM_OTHER_PLACEHOLDER).as_ref())
        }
        QuestionKind::MultiChoice { options, checked } => {
            push_choices(lines, view, options, ["☑", "☐"], |idx| {
                checked.get(idx).copied().unwrap_or(false)
            });
            let cursor = push_other_answer(
                lines,
                view,
                t!(app::FORM_CUSTOM_OPTION_PLACEHOLDER).as_ref(),
            );
            push_next_button(lines, view);
            cursor
        }
        QuestionKind::Text(input) | QuestionKind::Number { text: input, .. } => {
            push_text_answer(lines, view, input)
        }
        QuestionKind::Boolean(value) => {
            push_boolean_answer(lines, view, *value);
            None
        }
    }
}

fn push_choices(
    lines: &mut Vec<FormLine>,
    view: QuestionView<'_>,
    options: &[FormChoiceView],
    [picked_glyph, open_glyph]: [&str; 2],
    is_picked: impl Fn(usize) -> bool,
) {
    for (idx, option) in options.iter().enumerate() {
        let picked = is_picked(idx);
        let spec = OptionLineSpec {
            idx,
            glyph: if picked { picked_glyph } else { open_glyph },
            label: option.label.as_str(),
            description: option.description.as_deref(),
            focused: view.row_focused(idx),
            picked,
        };
        push_option_lines(lines, &spec, view.width);
    }
}

fn push_other_answer(
    lines: &mut Vec<FormLine>,
    view: QuestionView<'_>,
    placeholder: &str,
) -> CursorPosition {
    let other_idx = view.item.other_row_index()?;
    push_other_row(
        lines,
        view.item,
        view.focus,
        other_idx,
        placeholder,
        view.width,
    )
}

fn push_next_button(lines: &mut Vec<FormLine>, view: QuestionView<'_>) {
    if let Some(done_idx) = view.item.done_row_index() {
        let button = button_span(
            t!(app::FORM_NEXT).as_ref(),
            view.row_focused(done_idx),
            accent_color(),
        );
        lines.push((
            Line::from(vec![Span::raw("  "), button]),
            Some(HitTarget::FormOption(done_idx)),
        ));
    }
}

fn push_text_answer(
    lines: &mut Vec<FormLine>,
    view: QuestionView<'_>,
    input: &TextInput,
) -> CursorPosition {
    let editing = view.focus == QuestionFocus::Options;
    let row = lines.len();
    let field_width = view.width.saturating_sub(6).max(10);
    let (bg, prefix_style) = if editing {
        let bg = question_focus_bg();
        (bg, accent_style().bg(bg).add_modifier(Modifier::BOLD))
    } else {
        let bg = surface_bg();
        (bg, text_muted_style().bg(bg))
    };
    let mut spans = vec![Span::styled("  ▸ ", prefix_style)];
    spans.extend(input.render_spans(
        editing,
        t!(app::FORM_ANSWER_PLACEHOLDER).as_ref(),
        false,
        field_width,
        bg,
    ));
    lines.push((padded_line(spans, view.width, bg, editing), None));
    editing.then(|| ((4 + input.cursor_visual_col(field_width)) as u16, row))
}

fn push_boolean_answer(lines: &mut Vec<FormLine>, view: QuestionView<'_>, value: bool) {
    let focused = view.focus == QuestionFocus::Options;
    let label = if value {
        t!(app::FORM_YES)
    } else {
        t!(app::FORM_NO)
    };
    let (marker, bg, style) = if focused {
        let bg = question_focus_bg();
        ("▸", bg, accent_style().bg(bg).add_modifier(Modifier::BOLD))
    } else {
        let bg = surface_bg();
        (" ", bg, text_strong_style().bg(bg))
    };
    let spans = vec![Span::styled(format!("  {marker} {label}"), style)];
    lines.push((
        padded_line(spans, view.width, bg, focused),
        Some(HitTarget::FormOption(0)),
    ));
}

fn push_note_line(lines: &mut Vec<FormLine>, view: QuestionView<'_>) -> CursorPosition {
    let editing = view.focus == QuestionFocus::Note;
    let row = lines.len();
    let (prefix, bg, prefix_style) = if editing {
        let bg = question_focus_bg();
        (
            t!(app::FORM_NOTE_PREFIX_EDITING),
            bg,
            accent_style().bg(bg).add_modifier(Modifier::BOLD),
        )
    } else {
        (
            t!(app::FORM_NOTE_PREFIX),
            surface_bg(),
            Style::default().fg(text_faint_color()),
        )
    };
    let prefix_width = prefix.width();
    let field_width = view.width.saturating_sub(prefix_width + 2).max(10);
    let note = &view.item.note_input;
    let mut spans = vec![Span::styled(prefix, prefix_style)];
    spans.extend(note.render_spans(
        editing,
        t!(app::FORM_NOTE_PLACEHOLDER).as_ref(),
        false,
        field_width,
        bg,
    ));
    lines.push((
        padded_line(spans, view.width, bg, editing),
        Some(HitTarget::FormNote),
    ));
    editing.then(|| {
        (
            (prefix_width + note.cursor_visual_col(field_width)) as u16,
            row,
        )
    })
}
