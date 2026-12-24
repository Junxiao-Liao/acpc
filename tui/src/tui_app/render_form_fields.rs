use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::form_state::{FormFieldKind, FormState};
use crate::tui_app::markdown::wrap_source_plain;
use crate::tui_app::theme::{
    err_style, row_focus_bg, surface_bg, text_faint_color, text_strong_style, user_color,
    warn_style,
};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, render_dock_chrome, render_dock_footer, styled_field_row,
};

pub(crate) fn render_raw_json_dock(
    frame: &mut Frame<'_>,
    area: Rect,
    form: &FormState,
    hit_map: &mut HitMap,
) {
    let wrap_w = (area.width as usize).saturating_sub(2).max(8);
    let msg_lines = wrap_source_plain(&form.message, wrap_w);
    let err_lines = if form.error.is_empty() {
        Vec::new()
    } else {
        wrap_source_plain(&form.error, wrap_w)
    };
    let desired = (6
        + msg_lines.len().saturating_sub(1)
        + err_lines.len()
        + usize::from(form.confirm_cancel || form.resolving)) as u16;
    let inner = render_dock_chrome(
        frame,
        area,
        desired,
        t!(app::FORM_RAW_JSON_TITLE).as_ref(),
        t!(app::CTRL_F_HIDE).as_ref(),
        hit_map,
    );
    let w = inner.width as usize;
    let mut header = Vec::new();
    for chunk in &msg_lines {
        header.push(Line::from(Span::styled(
            format!("  {chunk}"),
            text_strong_style().add_modifier(Modifier::BOLD),
        )));
    }
    for chunk in &err_lines {
        header.push(Line::from(Span::styled(
            format!("  {chunk}"),
            err_style(),
        )));
    }
    if form.confirm_cancel {
        header.push(Line::from(Span::styled(
            t!(app::FORM_CANCEL_CONFIRM),
            warn_style().add_modifier(Modifier::BOLD),
        )));
    } else if form.resolving {
        header.push(Line::from(Span::styled(
            t!(app::FORM_RESOLVING),
            Style::default().fg(text_faint_color()),
        )));
    }
    header.push(Line::raw(""));
    let header_h = header.len() as u16;
    let content_height = inner.height.saturating_sub(1);
    frame.render_widget(
        Paragraph::new(header),
        Rect::new(inner.x, inner.y, inner.width, content_height.min(header_h)),
    );
    if content_height <= header_h {
        render_dock_footer(frame, inner, form_footer(form).as_ref());
        return;
    }
    let list_area = Rect::new(
        inner.x,
        inner.y + header_h,
        inner.width,
        content_height - header_h,
    );
    let mut spans = vec![Span::raw("  ")];
    spans.extend(form.raw_json.render_spans(
        true,
        "{}",
        false,
        w.saturating_sub(4),
        row_focus_bg(),
    ));
    frame.render_widget(Paragraph::new(Line::from(spans)), list_area);
    let cursor_x = inner
        .x
        .saturating_add(2 + form.raw_json.cursor_visual_col(w.saturating_sub(4)) as u16);
    if cursor_x < inner.x.saturating_add(inner.width) {
        frame.set_cursor_position((cursor_x, list_area.y));
    }
    render_dock_footer(frame, inner, form_footer(form).as_ref());
}

pub(crate) fn render_compact_fields_dock(
    frame: &mut Frame<'_>,
    area: Rect,
    form: &FormState,
    hit_map: &mut HitMap,
) {
    let wrap_w = (area.width as usize).saturating_sub(2).max(8);
    let msg_lines = wrap_source_plain(&form.message, wrap_w);
    let err_lines = if form.error.is_empty() {
        Vec::new()
    } else {
        wrap_source_plain(&form.error, wrap_w)
    };
    let desired = (form.fields.len().clamp(3, 10)
        + 6
        + msg_lines.len().saturating_sub(1)
        + err_lines.len()
        + usize::from(form.confirm_cancel || form.resolving)) as u16;
    let inner = render_dock_chrome(
        frame,
        area,
        desired,
        t!(app::FORM_COMPACT_TITLE).as_ref(),
        t!(app::CTRL_F_HIDE).as_ref(),
        hit_map,
    );
    let w = inner.width as usize;
    let mut header = Vec::new();
    for chunk in &msg_lines {
        header.push(Line::from(Span::styled(
            format!("  {chunk}"),
            text_strong_style().add_modifier(Modifier::BOLD),
        )));
    }
    header.push(Line::from(Span::styled(
        t!(app::FORM_NO_SECRETS),
        Style::default().fg(text_faint_color()),
    )));
    for chunk in &err_lines {
        header.push(Line::from(Span::styled(
            format!("  {chunk}"),
            err_style(),
        )));
    }
    if form.confirm_cancel {
        header.push(Line::from(Span::styled(
            t!(app::FORM_CANCEL_CONFIRM),
            warn_style().add_modifier(Modifier::BOLD),
        )));
    } else if form.resolving {
        header.push(Line::from(Span::styled(
            t!(app::FORM_RESOLVING),
            Style::default().fg(text_faint_color()),
        )));
    }
    header.push(Line::raw(""));
    let header_h = header.len() as u16;
    let content_height = inner.height.saturating_sub(1);
    frame.render_widget(
        Paragraph::new(header),
        Rect::new(inner.x, inner.y, inner.width, content_height.min(header_h)),
    );
    if content_height <= header_h {
        render_dock_footer(frame, inner, form_footer(form).as_ref());
        return;
    }
    let list_area = Rect::new(
        inner.x,
        inner.y + header_h,
        inner.width,
        content_height - header_h,
    );
    let view_h = list_area.height as usize;
    let max_scroll = form.fields.len().saturating_sub(view_h);
    let scroll = form
        .selected
        .saturating_sub(view_h.saturating_sub(1))
        .min(max_scroll);
    let mut lines = Vec::new();
    for (offset, (idx, field)) in form
        .fields
        .iter()
        .enumerate()
        .skip(scroll)
        .take(view_h)
        .enumerate()
    {
        let active = idx == form.selected;
        let bg = if active { row_focus_bg() } else { surface_bg() };
        let req = if field.required { "*" } else { "" };
        let value_width = w.saturating_sub(24).max(8);
        let val_spans = match &field.kind {
            FormFieldKind::Text(input) => input.render_spans(
                active,
                t!(app::FORM_EMPTY_PLACEHOLDER).as_ref(),
                false,
                value_width,
                bg,
            ),
            FormFieldKind::Number { text, .. } => text.render_spans(
                active,
                t!(app::FORM_NUMBER_PLACEHOLDER).as_ref(),
                false,
                value_width,
                bg,
            ),
            FormFieldKind::Boolean(b) => vec![Span::styled(
                if *b {
                    format!("[x] {}", t!(app::BOOL_TRUE))
                } else {
                    format!("[ ] {}", t!(app::BOOL_FALSE))
                },
                Style::default().fg(user_color()).bg(bg),
            )],
            FormFieldKind::Enum { options, selected } => {
                let choice = options
                    .get(*selected)
                    .map(|c| c.label.as_str())
                    .unwrap_or("");
                vec![Span::styled(
                    format!("‹ {choice} ›"),
                    Style::default().fg(user_color()).bg(bg),
                )]
            }
            FormFieldKind::MultiSelect {
                options,
                checked,
                cursor,
            } => {
                let text = options
                    .iter()
                    .enumerate()
                    .map(|(i, c)| {
                        let mark = if checked.get(i).copied().unwrap_or(false) {
                            "x"
                        } else {
                            " "
                        };
                        if active && i == *cursor {
                            format!(">[{mark}] {}", c.label)
                        } else {
                            format!("[{mark}] {}", c.label)
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("  ");
                vec![Span::styled(text, Style::default().fg(user_color()).bg(bg))]
            }
        };
        hit_map.push_target(
            Rect::new(list_area.x, list_area.y + offset as u16, list_area.width, 1),
            HitTarget::FormField(idx),
        );
        lines.push(styled_field_row(
            active,
            w,
            &format!("{}{req}", field.label),
            18,
            val_spans,
            "",
        ));
    }
    frame.render_widget(Paragraph::new(lines), list_area);
    if let Some(field) = form.fields.get(form.selected) {
        let input = match &field.kind {
            FormFieldKind::Text(input) => Some(input),
            FormFieldKind::Number { text, .. } => Some(text),
            _ => None,
        };
        if let Some(input) = input {
            let cursor_x = inner
                .x
                .saturating_add(20 + input.cursor_visual_col(w.saturating_sub(24).max(8)) as u16);
            let row = list_area.y + form.selected.saturating_sub(scroll) as u16;
            if cursor_x < inner.x.saturating_add(inner.width) {
                frame.set_cursor_position((cursor_x, row));
            }
        }
    }
    render_dock_footer(frame, inner, form_footer(form).as_ref());
}

fn form_footer(form: &FormState) -> std::borrow::Cow<'static, str> {
    if form.confirm_cancel {
        t!(app::FORM_FOOTER_CANCEL)
    } else {
        t!(app::FORM_FOOTER_FIELDS)
    }
}
