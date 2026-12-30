use std::iter;
use std::ops::Range;

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

use crate::tui_app::markdown::{wrap_name, wrap_words};
use crate::tui_app::text_input::TextInput;
use crate::tui_app::theme::{
    accent_color, err_color, filled_style, surface_bg, text_color, text_faint_color,
    text_muted_style, text_strong_style, warn_color,
};
use crate::tui_app::tiers_state::{TiersRow, TiersScreen};
use crate::tui_app::ui_chrome::{HitTarget, button_span, current_choice_mark, styled_field_row};

const LABEL_WIDTH: usize = 22;
const MAX_LABEL_WIDTH: usize = 40;
const GUTTER_WIDTH: usize = 2;

pub(super) enum FieldValue {
    Set(String),
    Fallback(String),
}

impl FieldValue {
    pub(super) fn or_fallback(value: &str, fallback: impl Into<String>) -> Self {
        if value.is_empty() {
            Self::Fallback(fallback.into())
        } else {
            Self::Set(value.to_owned())
        }
    }

    pub(super) fn text(self) -> String {
        match self {
            Self::Set(text) | Self::Fallback(text) => text,
        }
    }
}

pub(super) struct RowHit {
    pub line: usize,
    pub columns: Option<Range<usize>>,
    pub target: HitTarget,
}

pub(super) struct ValuePart {
    span: Span<'static>,
    click_step: Option<isize>,
}

impl ValuePart {
    pub(super) fn stepping(span: Span<'static>, delta: isize) -> Self {
        Self {
            span,
            click_step: Some(delta),
        }
    }
}

impl From<Span<'static>> for ValuePart {
    fn from(span: Span<'static>) -> Self {
        Self {
            span,
            click_step: None,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct InputCounter<'a> {
    pub input: &'a TextInput,
    pub placeholder: &'a str,
    pub counter: &'a str,
    pub count: usize,
    pub max: usize,
}

pub(super) struct TiersRows<'a> {
    pub screen: &'a TiersScreen,
    pub width: usize,
    pub label_width: usize,
    pub lines: Vec<Line<'static>>,
    pub hits: Vec<RowHit>,
    pub focused_line: usize,
}

impl<'a> TiersRows<'a> {
    pub(super) fn new(screen: &'a TiersScreen, width: usize) -> Self {
        let max_label_width = (width / 2).clamp(LABEL_WIDTH, MAX_LABEL_WIDTH);
        let widest_harness = screen
            .configured
            .iter()
            .map(|(id, _)| id.width() + 3)
            .filter(|needed| *needed <= max_label_width)
            .max()
            .unwrap_or(0);
        Self {
            screen,
            width,
            label_width: widest_harness.max(LABEL_WIDTH),
            lines: Vec::new(),
            hits: Vec::new(),
            focused_line: 0,
        }
    }

    fn label_column(&self) -> usize {
        GUTTER_WIDTH + self.label_width
    }

    fn value_column(&self) -> usize {
        self.label_column() + 1
    }

    pub(super) fn is_focused(&self, row: TiersRow) -> bool {
        self.screen.focused == row
    }

    pub(super) fn push_blank(&mut self) {
        self.lines.push(Line::raw(""));
    }

    pub(super) fn push_text(&mut self, text: String, style: Style) {
        self.lines.push(Line::from(Span::styled(text, style)));
    }

    pub(super) fn push_section_header(&mut self, title: &str) {
        self.push_text(
            format!("  {title}"),
            text_strong_style().add_modifier(Modifier::BOLD),
        );
    }

    pub(super) fn push_warning(&mut self, warning: &str) {
        let style = Style::default().fg(warn_color());
        let value_column = self.value_column();
        for row in wrap_words(warning, self.width.saturating_sub(value_column).max(12)) {
            self.push_text(
                format!("{}{}", " ".repeat(value_column), row.text.trim_end()),
                style,
            );
        }
    }

    pub(super) fn push_field(&mut self, row: TiersRow, label: &str, value: Vec<ValuePart>) {
        self.push_parts(row, label, self.label_width, value);
    }

    pub(super) fn push_text_field(&mut self, row: TiersRow, label: &str, value: &FieldValue) {
        let focused = self.is_focused(row) && self.screen.dropdown.is_none();
        let arrows = focused && self.screen.focus_has_steps();
        let mut lines = self.value_lines(value, focused, arrows).into_iter();
        self.push_field(row, label, lines.next().unwrap_or_default());
        self.push_wrapped(row, lines);
    }

    pub(super) fn push_input_with_counter(
        &mut self,
        row: TiersRow,
        label: &str,
        field: InputCounter<'_>,
    ) {
        let counter_text = format!(" {}", field.counter);
        let counter_width = counter_text.width();
        let width = self
            .width
            .saturating_sub(self.label_column() + 2 + counter_width)
            .max(10);
        let spans = field
            .input
            .render_spans(true, field.placeholder, false, width, surface_bg());
        let counter_color = if field.count >= field.max {
            err_color()
        } else if field.count * 10 >= field.max * 9 {
            warn_color()
        } else {
            text_faint_color()
        };
        let parts = iter::once(Span::styled(" ", Style::default().bg(surface_bg())))
            .chain(spans)
            .chain(iter::once(Span::styled(
                counter_text,
                Style::default().fg(counter_color).bg(surface_bg()),
            )))
            .map(ValuePart::from)
            .collect();
        self.push_field(row, label, parts);
    }

    pub(super) fn push_note(&mut self, row: TiersRow, note: &str) {
        for line in wrap_words(
            note,
            self.width.saturating_sub(self.label_column() + 2).max(12),
        ) {
            let text = Span::styled(format!(" {}", line.text.trim_end()), text_muted_style());
            self.push_line(row, false, "", self.label_width, vec![text.into()]);
        }
    }

    pub(super) fn push_candidate(&mut self, row: TiersRow, intelligence: &str, summary: &str) {
        let focused = self.is_focused(row);
        let mut lines = self
            .value_lines(&FieldValue::Set(summary.to_owned()), false, false)
            .into_iter();
        let stepper = value_parts(intelligence, value_style(focused, false), focused, focused);
        let padding = " ".repeat(self.label_width.saturating_sub(intelligence.width() + 3));
        let parts = iter::once(Span::raw(" ").into())
            .chain(stepper)
            .chain(iter::once(Span::raw(padding).into()))
            .chain(lines.next().unwrap_or_default())
            .collect();
        self.push_parts(row, "", 0, parts);
        self.push_wrapped(row, lines);
    }

    fn value_lines(&self, value: &FieldValue, focused: bool, arrows: bool) -> Vec<Vec<ValuePart>> {
        let (shown, is_set) = match value {
            FieldValue::Set(text) => (text, true),
            FieldValue::Fallback(text) => (text, false),
        };
        let texts = wrap_name(shown, self.width.saturating_sub(self.label_column() + 2));
        let last = texts.len().saturating_sub(1);
        let style = value_style(focused, is_set);
        texts
            .iter()
            .enumerate()
            .map(|(index, text)| {
                value_parts(text, style, arrows && index == 0, arrows && index == last)
            })
            .collect()
    }

    fn push_wrapped(&mut self, row: TiersRow, lines: impl Iterator<Item = Vec<ValuePart>>) {
        for parts in lines {
            self.push_line(row, false, "", self.label_width, parts);
        }
    }

    fn push_parts(
        &mut self,
        row: TiersRow,
        label: &str,
        label_width: usize,
        parts: Vec<ValuePart>,
    ) {
        let focused = self.is_focused(row);
        if focused {
            self.focused_line = self.lines.len();
        }
        self.push_line(row, focused, label, label_width, parts);
    }

    fn push_line(
        &mut self,
        row: TiersRow,
        focused: bool,
        label: &str,
        label_width: usize,
        parts: Vec<ValuePart>,
    ) {
        let line = self.lines.len();
        let starts = parts
            .iter()
            .scan(GUTTER_WIDTH + label_width, |column, part| {
                let start = *column;
                *column += part.span.content.width();
                Some(start..*column)
            });
        let steps: Vec<RowHit> = starts
            .zip(&parts)
            .filter_map(|(columns, part)| {
                part.click_step.map(|delta| RowHit {
                    line,
                    columns: Some(columns),
                    target: HitTarget::TiersStep(row, delta),
                })
            })
            .collect();
        let spans = parts.into_iter().map(|part| part.span).collect();
        self.push_target(
            styled_field_row(focused, self.width, label, label_width, spans, ""),
            HitTarget::TiersRow(row),
        );
        self.hits.extend(steps);
    }

    pub(super) fn push_action(&mut self, row: TiersRow, label: &str, depth: usize) {
        let focused = self.is_focused(row);
        let button = button_span(label, focused, accent_color());
        self.push_parts(row, "", 2 * depth - 1, vec![button.into()]);
    }

    pub(super) fn push_dropdown_option(
        &mut self,
        index: usize,
        name: &str,
        assigned: bool,
        highlighted: bool,
    ) {
        let style = if highlighted {
            self.focused_line = self.lines.len();
            filled_style(accent_color())
        } else {
            Style::default().fg(text_color()).bg(surface_bg())
        };
        let markers = iter::once(current_choice_mark(assigned))
            .chain(iter::repeat(current_choice_mark(false)));
        let parts = wrap_name(name, self.width.saturating_sub(self.label_column() + 3));
        for (marker, part) in markers.zip(parts) {
            self.push_target(
                indented_line(
                    self.label_column(),
                    Span::styled(format!("{marker}{part} "), style),
                ),
                HitTarget::TiersDropdownOption(index),
            );
        }
    }

    fn push_target(&mut self, line: Line<'static>, target: HitTarget) {
        self.hits.push(RowHit {
            line: self.lines.len(),
            columns: None,
            target,
        });
        self.lines.push(line);
    }
}

fn indented_line(indent: usize, span: Span<'static>) -> Line<'static> {
    Line::from(vec![
        Span::styled(" ".repeat(indent), Style::default().bg(surface_bg())),
        span,
    ])
}

fn value_parts(text: &str, style: Style, left_arrow: bool, right_arrow: bool) -> Vec<ValuePart> {
    let side = |shows_arrow: bool, arrow: &'static str, delta: isize| {
        if shows_arrow {
            ValuePart::stepping(Span::styled(arrow, style), delta)
        } else {
            Span::styled(" ", style).into()
        }
    };
    vec![
        side(left_arrow, "‹", -1),
        Span::styled(text.to_owned(), style).into(),
        side(right_arrow, "›", 1),
    ]
}

fn value_style(focused: bool, is_set: bool) -> Style {
    if focused {
        filled_style(accent_color())
    } else if is_set {
        Style::default()
            .fg(text_color())
            .bg(surface_bg())
            .add_modifier(Modifier::BOLD)
    } else {
        text_muted_style().bg(surface_bg())
    }
}
