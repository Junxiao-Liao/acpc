use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::form_state::{
    FormLayout, FormState, QuestionFocus, QuestionForm, QuestionItem, QuestionKind,
};
use crate::tui_app::markdown::wrap_source_plain;
use crate::tui_app::render_form_fields::{render_compact_fields_dock, render_raw_json_dock};
use crate::tui_app::render_form_question_parts::{
    padded_line, push_form_error_lines, push_form_message_lines, push_option_lines,
    push_other_row, question_focus_bg, question_kind_badge, render_review_body,
};
use crate::tui_app::theme::{
    accent_color, accent_style, ok_color, on_accent_color, surface_bg, text_faint_color,
    text_muted_style, text_strong_style, warn_style,
};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, ScrollZone, button_span, render_dock_chrome, render_dock_footer,
    render_scrollbar,
};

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
        if qform.is_in_review() {
            render_review_body(
                frame,
                body,
                qform,
                form,
                scrollbar_dragging,
                hit_map,
            );
        } else if let Some(item) = qform.current_item() {
            render_question_body(
                frame,
                body,
                item,
                qform,
                form,
                scrollbar_dragging,
                hit_map,
            );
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

fn render_question_body(
    frame: &mut Frame<'_>,
    area: Rect,
    item: &QuestionItem,
    qform: &QuestionForm,
    form: &FormState,
    scrollbar_dragging: bool,
    hit_map: &mut HitMap,
) {
    let focus = qform.focus;
    let w = area.width as usize;
    let req = if item.required { " *" } else { "" };
    let title_text = format!("{}{req}", item.label);
    let mut lines: Vec<(Line<'static>, Option<HitTarget>)> = Vec::new();
    push_form_message_lines(&mut lines, &form.message, w);
    push_form_error_lines(&mut lines, &form.error, w);
    for chunk in wrap_source_plain(&title_text, w.saturating_sub(4).max(12)) {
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
    if let Some(desc) = &item.description {
        for chunk in wrap_source_plain(desc, w.saturating_sub(4).max(12)) {
            lines.push((
                Line::from(Span::styled(
                    format!("  {chunk}"),
                    text_muted_style(),
                )),
                None,
            ));
        }
    }
    lines.push((Line::raw(""), None));

    let mut cursor_pos: Option<(u16, usize)> = None;
    match &item.kind {
        QuestionKind::SingleChoice { options, chosen } => {
            for (idx, opt) in options.iter().enumerate() {
                let focused = focus == QuestionFocus::Options && item.cursor == idx;
                let picked = *chosen == Some(idx);
                let glyph = if picked { "●" } else { "○" };
                push_option_lines(
                    &mut lines,
                    crate::tui_app::render_form_question_parts::OptionLineSpec {
                        idx,
                        glyph,
                        label: opt.label.as_str(),
                        description: opt.description.as_deref(),
                        focused,
                        picked,
                    },
                    w,
                );
            }
            if let Some(other_idx) = item.other_row_index() {
                cursor_pos = push_other_row(
                    &mut lines,
                    item,
                    focus,
                    other_idx,
                    t!(app::FORM_OTHER_PLACEHOLDER).as_ref(),
                    w,
                );
            }
        }
        QuestionKind::MultiChoice { options, checked } => {
            for (idx, opt) in options.iter().enumerate() {
                let focused = focus == QuestionFocus::Options && item.cursor == idx;
                let picked = checked.get(idx).copied().unwrap_or(false);
                let glyph = if picked { "☑" } else { "☐" };
                push_option_lines(
                    &mut lines,
                    crate::tui_app::render_form_question_parts::OptionLineSpec {
                        idx,
                        glyph,
                        label: opt.label.as_str(),
                        description: opt.description.as_deref(),
                        focused,
                        picked,
                    },
                    w,
                );
            }
            if let Some(other_idx) = item.other_row_index() {
                cursor_pos = push_other_row(
                    &mut lines,
                    item,
                    focus,
                    other_idx,
                    t!(app::FORM_CUSTOM_OPTION_PLACEHOLDER).as_ref(),
                    w,
                );
            }
            if let Some(done_idx) = item.done_row_index() {
                let focused = focus == QuestionFocus::Options && item.cursor == done_idx;
                let btn = button_span(t!(app::FORM_NEXT).as_ref(), focused, accent_color());
                lines.push((
                    Line::from(vec![Span::raw("  "), btn]),
                    Some(HitTarget::FormOption(done_idx)),
                ));
            }
        }
        QuestionKind::Text(input) | QuestionKind::Number { text: input, .. } => {
            let editing = focus == QuestionFocus::Options;
            let row_idx = lines.len();
            let prefix = "  ▸ ";
            let field_w = w.saturating_sub(6).max(10);
            let bg = if editing {
                question_focus_bg()
            } else {
                surface_bg()
            };
            let mut spans = vec![Span::styled(
                prefix,
                if editing {
                    accent_style().bg(bg).add_modifier(Modifier::BOLD)
                } else {
                    text_muted_style().bg(bg)
                },
            )];
            spans.extend(input.render_spans(
                editing,
                t!(app::FORM_ANSWER_PLACEHOLDER).as_ref(),
                false,
                field_w,
                bg,
            ));
            lines.push((padded_line(spans, w, bg, editing), None));
            if editing {
                cursor_pos = Some(((4 + input.cursor_visual_col(field_w)) as u16, row_idx));
            }
        }
        QuestionKind::Boolean(val) => {
            let focused = focus == QuestionFocus::Options;
            let label = if *val {
                t!(app::FORM_YES)
            } else {
                t!(app::FORM_NO)
            };
            let bg = if focused {
                question_focus_bg()
            } else {
                surface_bg()
            };
            let spans = vec![Span::styled(
                format!("  {} {label}", if focused { "▸" } else { " " }),
                if focused {
                    accent_style().bg(bg).add_modifier(Modifier::BOLD)
                } else {
                    text_strong_style().bg(bg)
                },
            )];
            lines.push((
                padded_line(spans, w, bg, focused),
                Some(HitTarget::FormOption(0)),
            ));
        }
    }

    lines.push((Line::raw(""), None));
    let editing = focus == QuestionFocus::Note;
    let row_idx = lines.len();
    let prefix = if editing {
        t!(app::FORM_NOTE_PREFIX_EDITING)
    } else {
        t!(app::FORM_NOTE_PREFIX)
    };
    let prefix_w = prefix.width();
    let field_w = w.saturating_sub(prefix_w + 2).max(10);
    let bg = if editing {
        question_focus_bg()
    } else {
        surface_bg()
    };
    let mut spans = vec![Span::styled(
        prefix,
        if editing {
            accent_style().bg(bg).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(text_faint_color())
        },
    )];
    spans.extend(item.note_input.render_spans(
        editing,
        t!(app::FORM_NOTE_PLACEHOLDER).as_ref(),
        false,
        field_w,
        bg,
    ));
    lines.push((
        padded_line(spans, w, bg, editing),
        Some(HitTarget::FormNote),
    ));
    if editing {
        cursor_pos = Some((
            (prefix_w + item.note_input.cursor_visual_col(field_w)) as u16,
            row_idx,
        ));
    }

    let view_h = area.height as usize;
    if view_h == 0 {
        return;
    }
    let focus_line = cursor_pos
        .map(|(_, row)| row)
        .or_else(|| {
            lines.iter().position(|(_, target)| {
                matches!(target, Some(HitTarget::FormOption(idx)) if *idx == item.cursor)
            })
        })
        .unwrap_or(0);
    let total = lines.len();
    let max_scroll = total.saturating_sub(view_h);
    let mut scroll = qform.scroll.min(max_scroll);
    if qform.follow_focus {
        if focus_line < scroll {
            scroll = focus_line;
        } else if focus_line >= scroll + view_h {
            scroll = focus_line.saturating_add(1).saturating_sub(view_h);
        }
    }
    hit_map.push_scroll_zone(area, ScrollZone::Form);

    let mut rendered = Vec::with_capacity(view_h);
    for (offset, (line, target)) in lines.into_iter().skip(scroll).take(view_h).enumerate() {
        if let Some(hit) = target {
            hit_map.push_target(
                Rect::new(area.x, area.y + offset as u16, area.width, 1),
                hit,
            );
        }
        rendered.push(line);
    }
    frame.render_widget(Paragraph::new(rendered), area);
    if let Some(sb) = render_scrollbar(
        frame,
        area,
        total,
        view_h,
        scroll,
        scrollbar_dragging,
    ) {
        hit_map.push_scrollbar(ScrollZone::Form, sb);
    }
    if let Some((cx, row)) = cursor_pos
        && row >= scroll
        && row < scroll + view_h
    {
        let abs_x = area.x.saturating_add(cx);
        let abs_y = area.y + (row - scroll) as u16;
        if abs_x < area.x.saturating_add(area.width) {
            frame.set_cursor_position((abs_x, abs_y));
        }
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
