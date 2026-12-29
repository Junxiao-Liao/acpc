use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use super::form_body::{FormBody, FormInputRow, FormRow, plain_style, with_margin};
use super::form_key_hints::form_key_hints;
use super::question_rows::{push_question, push_review};
use crate::strings::{app, forms};
use crate::tui_app::form_state::{FieldsForm, FormFieldKind, FormLayout, FormState};
use crate::tui_app::hit_targets::{HitMap, HitTarget};
use crate::tui_app::markdown::wrap_text;
use crate::tui_app::question_form::{QuestionForm, yes_or_no};
use crate::tui_app::render::render_hairline;
use crate::tui_app::text_sanitize::pad_display_width;
use crate::tui_app::theme::{
    accent_color, border_focus_color, err_style, filled_style, ok_style, surface_bg,
    text_faint_color, text_muted_style, title_style, warn_style,
};
use crate::tui_app::ui_chrome::preserve_inner_spaces;

const ROWS_ABOVE_THE_DOCK: u16 = 6;
const SMALLEST_DOCK_ROWS: u16 = 8;
const RULE_AND_TITLE_ROWS: usize = 2;
const KEY_HINT_ROWS: usize = 1;
const ERROR_ROWS: usize = 3;

pub(crate) struct FormDock<'a> {
    form: &'a FormState,
    title: String,
    hide_hint: Line<'static>,
    tabs: Option<&'a QuestionForm>,
    body: FormBody,
    error: Vec<Line<'static>>,
}

impl<'a> FormDock<'a> {
    pub(crate) fn new(form: &'a FormState, waiting_approvals: usize, width: u16) -> Self {
        let approvals = (waiting_approvals > 0).then(|| {
            let count = t!(app::WORKERS_NEED_APPROVAL, count = waiting_approvals);
            Span::styled(format!("{count} · "), warn_style())
        });
        let hide_hint = Line::from_iter(
            approvals
                .into_iter()
                .chain([Span::styled(t!(forms::HIDE), text_muted_style())]),
        );
        let title_width = usize::from(width).saturating_sub(hide_hint.width() + 3);
        let mut message = wrap_text(&form.message, title_width).into_iter();
        let title = message.next().unwrap_or_default();
        let mut body = FormBody::new(width);
        let further_message = message.collect::<Vec<_>>().join("\n");
        if !further_message.is_empty() {
            body.push_text(&further_message, plain_style());
            body.push_blank();
        }
        let tabs = match &form.layout {
            FormLayout::Fields(fields) => {
                push_fields(&mut body, fields);
                None
            }
            FormLayout::Questions(questions) => {
                match questions.current_item() {
                    Some(item) => push_question(&mut body, questions, item),
                    None => push_review(&mut body, questions),
                }
                Some(questions).filter(|questions| !questions.has_one_question())
            }
        };
        let error = wrap_text(&form.error, usize::from(width).saturating_sub(2))
            .into_iter()
            .take(ERROR_ROWS)
            .map(|line| with_margin(line, err_style()))
            .collect();
        Self {
            form,
            title,
            hide_hint,
            tabs,
            body,
            error,
        }
    }

    pub(crate) fn height(&self, screen_height: u16) -> u16 {
        let wanted = RULE_AND_TITLE_ROWS
            + usize::from(self.tabs.is_some())
            + self.body.height()
            + self.error.len()
            + KEY_HINT_ROWS;
        let available = screen_height
            .saturating_sub(ROWS_ABOVE_THE_DOCK)
            .max(SMALLEST_DOCK_ROWS)
            .min(screen_height);
        u16::try_from(wanted).unwrap_or(u16::MAX).min(available)
    }

    pub(crate) fn render(
        self,
        frame: &mut Frame<'_>,
        area: Rect,
        scrollbar_dragging: bool,
        hit_map: &mut HitMap,
    ) {
        let rows = |count: usize| Constraint::Length(count as u16);
        let [rule, title, tabs, body, error, keys] = Layout::vertical([
            rows(1),
            rows(1),
            rows(usize::from(self.tabs.is_some())),
            Constraint::Fill(1),
            rows(self.error.len()),
            rows(KEY_HINT_ROWS),
        ])
        .areas(area);
        frame.render_widget(
            Block::default().style(Style::default().bg(surface_bg())),
            area,
        );
        render_hairline(frame, rule, border_focus_color());
        render_title(frame, title, self.title, self.hide_hint, hit_map);
        if let Some(questions) = self.tabs {
            render_question_tabs(frame, tabs, questions, hit_map);
        }
        self.body.render(
            frame,
            body,
            self.form.scrolled_to,
            scrollbar_dragging,
            hit_map,
        );
        frame.render_widget(Paragraph::new(self.error), error);
        let (hints, style) = form_key_hints(self.form);
        frame.render_widget(with_margin(hints, style), keys);
        preserve_inner_spaces(frame, area);
    }
}

fn render_title(
    frame: &mut Frame<'_>,
    area: Rect,
    title: String,
    hide_hint: Line<'static>,
    hit_map: &mut HitMap,
) {
    let [title_area, hide_area, _] = Layout::horizontal([
        Constraint::Fill(1),
        Constraint::Length(hide_hint.width() as u16),
        Constraint::Length(1),
    ])
    .areas(area);
    frame.render_widget(with_margin(title, title_style()), title_area);
    frame.render_widget(hide_hint, hide_area);
    hit_map.push_target(hide_area, HitTarget::FormHide);
}

fn render_question_tabs(
    frame: &mut Frame<'_>,
    area: Rect,
    form: &QuestionForm,
    hit_map: &mut HitMap,
) {
    let total = form.items.len();
    let answered = form.items.iter().filter(|item| item.is_answered()).count();
    let all_answered = answered == total;
    let progress = if form.current < total {
        format!("{}/{total}", form.current + 1)
    } else {
        format!("{answered}/{total}")
    };
    let progress_width = progress.width() as u16 + 1;
    let tabs_available = area.width.saturating_sub(1 + progress_width + 1);
    let tabs = form
        .items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let mark = if item.is_answered() { "[✓]" } else { "[ ]" };
            (format!(" {mark} Q{} ", index + 1), item.is_answered())
        })
        .chain([(t!(forms::SUBMIT_TAB).into_owned(), all_answered)])
        .collect::<Vec<_>>();
    let widths = tabs
        .iter()
        .map(|(label, _)| label.width() as u16 + 1)
        .collect::<Vec<_>>();
    let first_tab = first_visible_tab(&widths, form.current, tabs_available);
    let right_limit = area.right().saturating_sub(progress_width + 1);
    let mut left = area.x + 1;
    for (index, ((label, answered), width)) in
        tabs.into_iter().zip(widths).enumerate().skip(first_tab)
    {
        let tab_area = Rect::new(left, area.y, width - 1, 1);
        if tab_area.right() > right_limit {
            break;
        }
        let style = if index == form.current {
            filled_style(accent_color())
        } else if answered {
            ok_style()
        } else {
            text_muted_style()
        };
        frame.render_widget(Span::styled(label, style), tab_area);
        hit_map.push_target(tab_area, HitTarget::FormTab(index));
        left += width;
    }
    if area.width > progress_width + 1 {
        let progress_area = Rect::new(
            area.right().saturating_sub(progress_width),
            area.y,
            progress.width() as u16,
            1,
        );
        frame.render_widget(Span::styled(progress, text_muted_style()), progress_area);
    }
}

fn first_visible_tab(widths: &[u16], current: usize, available: u16) -> usize {
    let shown_until_current = |first: usize| {
        widths
            .iter()
            .take(current + 1)
            .skip(first)
            .fold(0u16, |sum, width| sum.saturating_add(*width))
    };
    (0..current)
        .find(|first| shown_until_current(*first) <= available)
        .unwrap_or(current)
}

fn push_fields(body: &mut FormBody, form: &FieldsForm) {
    if form.fields.is_empty() {
        return;
    }
    body.push_text(
        &t!(forms::NO_SECRETS),
        Style::default().fg(text_faint_color()),
    );
    body.push_blank();
    let label_width = form.label_width();
    for (index, field) in form.fields.iter().enumerate() {
        let focused = form.selected == index;
        let lead = pad_display_width(&field.shown_label(), label_width);
        let target = HitTarget::FormField(index);
        let value = match &field.kind {
            FormFieldKind::Text(input) | FormFieldKind::Number { text: input, .. } => {
                let placeholder = match field.kind {
                    FormFieldKind::Number { .. } => t!(forms::NUMBER_PLACEHOLDER),
                    _ => t!(forms::ANSWER_PLACEHOLDER),
                };
                body.push_input_row(&FormInputRow {
                    focused,
                    edited: focused,
                    lead,
                    lead_style: None,
                    input,
                    placeholder: &placeholder,
                    target: Some(target),
                });
                continue;
            }
            FormFieldKind::Boolean(answer) => yes_or_no(*answer).into_owned(),
            FormFieldKind::Enum { options, selected } => options
                .get(*selected)
                .map_or_else(String::new, |choice| choice.label.clone()),
        };
        body.push_row(&FormRow {
            focused,
            lead,
            lead_style: None,
            label: &format!("‹ {value} ›"),
            style: plain_style(),
            description: None,
            target,
        });
    }
}
