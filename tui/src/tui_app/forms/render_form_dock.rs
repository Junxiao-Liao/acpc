use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use rust_i18n::t;

use super::render_form_body::FormBodyCanvas;
use super::render_question_body::render_question_body;
use crate::strings::app;
use crate::tui_app::form_state::{
    FormLayout, FormState, QuestionFocus, QuestionForm, QuestionItem, QuestionKind,
};
use crate::tui_app::render_form_fields::{render_compact_fields_dock, render_raw_json_dock};
use crate::tui_app::render_form_question_parts::render_review_body;
use crate::tui_app::theme::{
    accent_color, ok_color, surface_bg, text_faint_color, text_muted_style, warn_style,
};
use crate::tui_app::ui_chrome::{HitMap, HitTarget, render_dock_chrome, render_dock_footer};

pub(crate) fn render_form_dock(
    frame: &mut Frame<'_>,
    area: Rect,
    form: &FormState,
    scrollbar_dragging: bool,
    hit_map: &mut HitMap,
) {
    match &form.layout {
        FormLayout::Questions(qform) => {
            render_question_dock(frame, area, form, qform, scrollbar_dragging, hit_map);
        }
        FormLayout::RawJson => render_raw_json_dock(frame, area, form, hit_map),
        FormLayout::CompactFields => render_compact_fields_dock(frame, area, form, hit_map),
    }
}

fn render_question_dock(
    frame: &mut Frame<'_>,
    area: Rect,
    form: &FormState,
    qform: &QuestionForm,
    scrollbar_dragging: bool,
    hit_map: &mut HitMap,
) {
    let max_h = ((area.height as usize) * 2 / 3).clamp(10, 26) as u16;
    let footer = question_footer(form, qform);
    let inner = render_dock_chrome(
        frame,
        area,
        max_h,
        t!(app::FORM_QUESTIONS_TITLE).as_ref(),
        t!(app::CTRL_F_HIDE).as_ref(),
        hit_map,
    );
    if inner.height < 4 || inner.width < 16 {
        return;
    }
    let w = inner.width as usize;
    let mut y = inner.y;
    let bottom = inner.y.saturating_add(inner.height);
    let content_bottom = bottom.saturating_sub(1);

    if !qform.hide_submit_tab() {
        render_question_tabs(frame, Rect::new(inner.x, y, inner.width, 1), qform, hit_map);
        y = y.saturating_add(1);
    }

    if form.confirm_cancel && y < content_bottom {
        let text = t!(app::FORM_CANCEL_CONFIRM_QUESTIONS);
        let mut spans = vec![Span::styled(
            format!("  {text}"),
            warn_style().add_modifier(Modifier::BOLD),
        )];
        let used: usize = spans.iter().map(|span| span.content.as_ref().width()).sum();
        if used < w {
            spans.push(Span::styled(
                " ".repeat(w - used),
                Style::default().bg(surface_bg()),
            ));
        }
        frame.render_widget(
            Paragraph::new(Line::from(spans)),
            Rect::new(inner.x, y, inner.width, 1),
        );
        y = y.saturating_add(1);
    } else if form.resolving && y < content_bottom {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                t!(app::FORM_RESOLVING),
                Style::default().fg(text_faint_color()),
            ))),
            Rect::new(inner.x, y, inner.width, 1),
        );
        y = y.saturating_add(1);
    }

    let body = Rect::new(inner.x, y, inner.width, content_bottom.saturating_sub(y));
    if body.height > 0 {
        let mut canvas = FormBodyCanvas {
            frame,
            area: body,
            hit_map,
            scrollbar_dragging,
        };
        if qform.is_in_review() {
            render_review_body(&mut canvas, qform, form);
        } else if let Some(item) = qform.current_item() {
            render_question_body(&mut canvas, item, qform, form);
        }
    }
    render_dock_footer(frame, inner, &footer);
}

fn render_question_tabs(
    frame: &mut Frame<'_>,
    area: Rect,
    qform: &QuestionForm,
    hit_map: &mut HitMap,
) {
    let mut spans = vec![Span::raw(" ")];
    let mut col = area.x + 1;
    let max_x = area.x.saturating_add(area.width);
    for (idx, item) in qform.items.iter().enumerate() {
        let active = idx == qform.current;
        let mark = if item.is_answered() { "[✓]" } else { "[ ]" };
        let label = format!(" {mark} Q{} ", idx + 1);
        let lw = label.width() as u16;
        if col.saturating_add(lw) > max_x {
            break;
        }
        let style = tab_style(active, item.is_answered());
        hit_map.push_target(Rect::new(col, area.y, lw, 1), HitTarget::FormTab(idx));
        spans.push(Span::styled(label, style));
        spans.push(Span::raw(" "));
        col = col.saturating_add(lw + 1);
    }
    let submit_idx = qform.items.len();
    let submit_label = t!(app::FORM_SUBMIT_TAB);
    let sw = submit_label.width() as u16;
    if col.saturating_add(sw) <= max_x {
        let active = qform.is_in_review();
        let all_answered = qform.items.iter().all(QuestionItem::is_answered);
        hit_map.push_target(
            Rect::new(col, area.y, sw, 1),
            HitTarget::FormTab(submit_idx),
        );
        spans.push(Span::styled(submit_label, tab_style(active, all_answered)));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn tab_style(active: bool, done: bool) -> Style {
    if active {
        Style::default()
            .fg(crate::tui_app::theme::on_accent_color())
            .bg(accent_color())
            .add_modifier(Modifier::BOLD)
    } else if done {
        Style::default().fg(ok_color()).bg(surface_bg())
    } else {
        text_muted_style().bg(surface_bg())
    }
}

fn question_footer(form: &FormState, qform: &QuestionForm) -> String {
    if form.confirm_cancel {
        return t!(app::FORM_FOOTER_CANCEL).into_owned();
    }
    if qform.is_in_review() {
        return t!(app::FORM_FOOTER_REVIEW).into_owned();
    }
    if matches!(qform.focus, QuestionFocus::Other | QuestionFocus::Note) {
        return t!(app::FORM_FOOTER_OTHER).into_owned();
    }
    let Some(item) = qform.current_item() else {
        return t!(app::FORM_FOOTER_SUBMIT).into_owned();
    };
    match &item.kind {
        QuestionKind::SingleChoice { .. } if qform.hide_submit_tab() => {
            t!(app::FORM_FOOTER_SINGLE_SUBMIT).into_owned()
        }
        QuestionKind::SingleChoice { .. } => t!(app::FORM_FOOTER_SINGLE_SELECT).into_owned(),
        QuestionKind::MultiChoice { .. } => t!(app::FORM_FOOTER_MULTI).into_owned(),
        QuestionKind::Boolean(_) => t!(app::FORM_FOOTER_BOOLEAN).into_owned(),
        QuestionKind::Text(_) | QuestionKind::Number { .. } => {
            t!(app::FORM_FOOTER_TEXT).into_owned()
        }
    }
}
