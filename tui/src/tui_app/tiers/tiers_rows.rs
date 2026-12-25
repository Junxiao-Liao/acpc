use std::iter;

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

use crate::tui_app::markdown::{wrap_source_plain, wrap_words};
use crate::tui_app::theme::{
    accent_color, filled_style, surface_bg, text_color, text_muted_style, text_strong_style,
    warn_color,
};
use crate::tui_app::tiers_state::{TiersRow, TiersScreen};
use crate::tui_app::ui_chrome::{HitTarget, button_span, styled_field_row};

pub(super) const LABEL_WIDTH: usize = 20;
const LABEL_COLUMN: usize = LABEL_WIDTH + 2;
const VALUE_COLUMN: usize = LABEL_COLUMN + 1;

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
}

pub(super) struct RowHit {
    pub line: usize,
    pub target: HitTarget,
}

pub(super) struct TiersRows<'a> {
    pub screen: &'a TiersScreen,
    pub width: usize,
    pub lines: Vec<Line<'static>>,
    pub hits: Vec<RowHit>,
    pub focused_line: usize,
}

impl<'a> TiersRows<'a> {
    pub(super) fn new(screen: &'a TiersScreen, width: usize) -> Self {
        Self {
            screen,
            width,
            lines: Vec::new(),
            hits: Vec::new(),
            focused_line: 0,
        }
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
        for row in wrap_words(warning, self.width.saturating_sub(VALUE_COLUMN).max(12)) {
            self.push_text(
                format!("{}{}", " ".repeat(VALUE_COLUMN), row.text.trim_end()),
                style,
            );
        }
    }

    pub(super) fn push_field(
        &mut self,
        row: TiersRow,
        label: &str,
        value_spans: Vec<Span<'static>>,
    ) {
        let line = styled_field_row(
            self.is_focused(row),
            self.width,
            label,
            LABEL_WIDTH,
            value_spans,
            "",
        );
        self.push_row(row, line);
    }

    pub(super) fn push_text_field(&mut self, row: TiersRow, label: &str, value: &FieldValue) {
        let (shown, is_set) = match value {
            FieldValue::Set(text) => (text, true),
            FieldValue::Fallback(text) => (text, false),
        };
        let focused = self.is_focused(row) && self.screen.dropdown.is_none();
        let mut parts = wrap_name(shown, self.width.saturating_sub(LABEL_COLUMN + 2)).into_iter();
        let first = parts.next().unwrap_or_default();
        self.push_field(row, label, vec![value_span(&first, focused, is_set)]);
        for part in parts {
            let line = styled_field_row(
                false,
                self.width,
                "",
                LABEL_WIDTH,
                vec![value_span(&part, focused, is_set)],
                "",
            );
            self.push_target(line, HitTarget::TiersRow(row));
        }
    }

    pub(super) fn push_action(&mut self, row: TiersRow, label: &str, depth: usize) {
        let focused = self.is_focused(row);
        let button = button_span(label, focused, accent_color());
        let line = styled_field_row(focused, self.width, "", 2 * depth - 1, vec![button], "");
        self.push_row(row, line);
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
        let markers = iter::once(if assigned { "● " } else { "  " }).chain(iter::repeat("  "));
        let parts = wrap_name(name, self.width.saturating_sub(LABEL_COLUMN + 3));
        for (marker, part) in markers.zip(parts) {
            self.push_target(
                indented_line(Span::styled(format!("{marker}{part} "), style)),
                HitTarget::TiersDropdownOption(index),
            );
        }
    }

    fn push_row(&mut self, row: TiersRow, line: Line<'static>) {
        if self.is_focused(row) {
            self.focused_line = self.lines.len();
        }
        self.push_target(line, HitTarget::TiersRow(row));
    }

    fn push_target(&mut self, line: Line<'static>, target: HitTarget) {
        self.hits.push(RowHit {
            line: self.lines.len(),
            target,
        });
        self.lines.push(line);
    }
}

fn wrap_name(name: &str, width: usize) -> Vec<String> {
    let width = width.max(8);
    name.split_inclusive(['/', '-', '_', ' '])
        .flat_map(|part| wrap_source_plain(part, width))
        .fold(Vec::new(), |mut rows: Vec<String>, part| {
            match rows.last_mut() {
                Some(row) if row.width() + part.trim_end().width() <= width => row.push_str(&part),
                _ => rows.push(part),
            }
            rows
        })
        .into_iter()
        .map(|row| row.trim_end().to_owned())
        .collect()
}

fn indented_line(span: Span<'static>) -> Line<'static> {
    Line::from(vec![
        Span::styled(" ".repeat(LABEL_COLUMN), Style::default().bg(surface_bg())),
        span,
    ])
}

pub(super) fn value_span(text: &str, focused: bool, set: bool) -> Span<'static> {
    let style = if focused {
        filled_style(accent_color())
    } else if set {
        Style::default()
            .fg(text_color())
            .bg(surface_bg())
            .add_modifier(Modifier::BOLD)
    } else {
        text_muted_style().bg(surface_bg())
    };
    Span::styled(format!(" {text} "), style)
}
