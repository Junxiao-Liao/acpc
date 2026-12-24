use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use rust_i18n::t;

use crate::strings::tiers;
use crate::tui_app::theme::{
    accent_color, on_accent_color, surface_bg, text_color, text_muted_style, text_strong_style,
};
use crate::tui_app::tiers_state::{TiersRow, TiersScreen};
use crate::tui_app::ui_chrome::{HitTarget, styled_field_row};

const LABEL_WIDTH: usize = 14;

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
        self.screen.focused_row() == Some(row)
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

    pub(super) fn push_note(&mut self, note: &str, style: Style) {
        self.push_text(format!("{}{note}", value_indent()), style);
    }

    pub(super) fn push_field(
        &mut self,
        row: TiersRow,
        label: &str,
        value_spans: Vec<Span<'static>>,
        focused_hint: &str,
    ) {
        let focused = self.is_focused(row);
        let line = styled_field_row(
            focused,
            self.width,
            label,
            LABEL_WIDTH,
            value_spans,
            if focused { focused_hint } else { "" },
        );
        self.push_row(row, line);
    }

    pub(super) fn push_model_field(&mut self, row: TiersRow, model: &str, fallback: String) {
        self.push_text_field(
            row,
            t!(tiers::FIELD_MODEL).as_ref(),
            model,
            fallback,
            t!(tiers::HINT_PICK).as_ref(),
        );
    }

    pub(super) fn push_effort_field(&mut self, row: TiersRow, effort: &str, can_step: bool) {
        let step_hint = t!(tiers::HINT_STEP);
        self.push_text_field(
            row,
            t!(tiers::FIELD_EFFORT).as_ref(),
            effort,
            t!(tiers::EFFORT_DEFAULT).into_owned(),
            if can_step { step_hint.as_ref() } else { "" },
        );
    }

    pub(super) fn push_text_field(
        &mut self,
        row: TiersRow,
        label: &str,
        value: &str,
        fallback: String,
        focused_hint: &str,
    ) {
        let shown = if value.is_empty() {
            fallback
        } else {
            value.to_owned()
        };
        let span = value_span(&shown, self.is_focused(row), !value.is_empty());
        self.push_field(row, label, vec![span], focused_hint);
    }

    pub(super) fn push_button(&mut self, row: TiersRow, button: Span<'static>) {
        self.push_row(row, indented_line(button));
    }

    pub(super) fn push_dropdown_option(&mut self, index: usize, option: Span<'static>) {
        self.push_target(indented_line(option), HitTarget::TiersDropdownOption(index));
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

fn value_indent() -> String {
    " ".repeat(LABEL_WIDTH + 2)
}

fn indented_line(span: Span<'static>) -> Line<'static> {
    Line::from(vec![
        Span::styled(value_indent(), Style::default().bg(surface_bg())),
        span,
    ])
}

pub(super) fn value_span(text: &str, focused: bool, set: bool) -> Span<'static> {
    let style = if focused {
        Style::default()
            .fg(on_accent_color())
            .bg(accent_color())
            .add_modifier(Modifier::BOLD)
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
