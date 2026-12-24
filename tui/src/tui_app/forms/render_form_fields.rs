use acpc_core::approvals::FormChoiceView;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::form_state::{FormFieldKind, FormState};
use crate::tui_app::markdown::wrap_source_plain;
use crate::tui_app::text_input::TextInput;
use crate::tui_app::theme::{
    err_style, row_focus_bg, surface_bg, text_faint_color, text_strong_style, user_color,
    warn_style,
};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, render_dock_chrome, render_dock_footer, styled_field_row,
};

struct FieldsDockSpec {
    title: std::borrow::Cow<'static, str>,
    content_rows: usize,
    warns_about_secrets: bool,
}

pub(crate) fn render_raw_json_dock(
    frame: &mut Frame<'_>,
    area: Rect,
    form: &FormState,
    hit_map: &mut HitMap,
) {
    let spec = FieldsDockSpec {
        title: t!(app::FORM_RAW_JSON_TITLE),
        content_rows: 0,
        warns_about_secrets: false,
    };
    let (inner, list_area) = render_dock_header(frame, area, form, &spec, hit_map);
    if let Some(list_area) = list_area {
        render_raw_json_input(frame, list_area, form);
    }
    render_dock_footer(frame, inner, form_footer(form).as_ref());
}

pub(crate) fn render_compact_fields_dock(
    frame: &mut Frame<'_>,
    area: Rect,
    form: &FormState,
    hit_map: &mut HitMap,
) {
    let spec = FieldsDockSpec {
        title: t!(app::FORM_COMPACT_TITLE),
        content_rows: form.fields.len().clamp(3, 10),
        warns_about_secrets: true,
    };
    let (inner, list_area) = render_dock_header(frame, area, form, &spec, hit_map);
    if let Some(list_area) = list_area {
        render_compact_field_rows(frame, list_area, form, hit_map);
    }
    render_dock_footer(frame, inner, form_footer(form).as_ref());
}

fn render_dock_header(
    frame: &mut Frame<'_>,
    area: Rect,
    form: &FormState,
    spec: &FieldsDockSpec,
    hit_map: &mut HitMap,
) -> (Rect, Option<Rect>) {
    let wrap_w = (area.width as usize).saturating_sub(2).max(8);
    let msg_lines = wrap_source_plain(&form.message, wrap_w);
    let err_lines = if form.error.is_empty() {
        Vec::new()
    } else {
        wrap_source_plain(&form.error, wrap_w)
    };
    let desired = (spec.content_rows
        + 6
        + msg_lines.len().saturating_sub(1)
        + err_lines.len()
        + usize::from(form.confirm_cancel || form.resolving)) as u16;
    let inner = render_dock_chrome(
        frame,
        area,
        desired,
        spec.title.as_ref(),
        t!(app::CTRL_F_HIDE).as_ref(),
        hit_map,
    );
    let header = header_lines(form, &msg_lines, &err_lines, spec.warns_about_secrets);
    let header_h = header.len() as u16;
    let content_height = inner.height.saturating_sub(1);
    frame.render_widget(
        Paragraph::new(header),
        Rect::new(inner.x, inner.y, inner.width, content_height.min(header_h)),
    );
    let list_area = (content_height > header_h).then(|| {
        Rect::new(
            inner.x,
            inner.y + header_h,
            inner.width,
            content_height - header_h,
        )
    });
    (inner, list_area)
}

fn header_lines(
    form: &FormState,
    msg_lines: &[String],
    err_lines: &[String],
    warns_about_secrets: bool,
) -> Vec<Line<'static>> {
    let mut header = Vec::new();
    for chunk in msg_lines {
        header.push(Line::from(Span::styled(
            format!("  {chunk}"),
            text_strong_style().add_modifier(Modifier::BOLD),
        )));
    }
    if warns_about_secrets {
        header.push(Line::from(Span::styled(
            t!(app::FORM_NO_SECRETS),
            Style::default().fg(text_faint_color()),
        )));
    }
    for chunk in err_lines {
        header.push(Line::from(Span::styled(format!("  {chunk}"), err_style())));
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
    header
}

fn render_raw_json_input(frame: &mut Frame<'_>, area: Rect, form: &FormState) {
    let value_width = (area.width as usize).saturating_sub(4);
    let mut spans = vec![Span::raw("  ")];
    spans.extend(
        form.raw_json
            .render_spans(true, "{}", false, value_width, row_focus_bg()),
    );
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
    place_input_cursor(frame, area, area.y, 2, &form.raw_json, value_width);
}

fn render_compact_field_rows(
    frame: &mut Frame<'_>,
    area: Rect,
    form: &FormState,
    hit_map: &mut HitMap,
) {
    let width = area.width as usize;
    let value_width = width.saturating_sub(24).max(8);
    let view_h = area.height as usize;
    let scroll = form
        .selected
        .saturating_sub(view_h.saturating_sub(1))
        .min(form.fields.len().saturating_sub(view_h));
    let visible = form.fields.iter().enumerate().skip(scroll).take(view_h);
    let mut lines = Vec::new();
    for (offset, (idx, field)) in visible.enumerate() {
        let active = idx == form.selected;
        let req = if field.required { "*" } else { "" };
        hit_map.push_target(
            Rect::new(area.x, area.y + offset as u16, area.width, 1),
            HitTarget::FormField(idx),
        );
        lines.push(styled_field_row(
            active,
            width,
            &format!("{}{req}", field.label),
            18,
            field_value_spans(&field.kind, active, value_width),
            "",
        ));
    }
    frame.render_widget(Paragraph::new(lines), area);
    if let Some(field) = form.fields.get(form.selected)
        && let FormFieldKind::Text(input) | FormFieldKind::Number { text: input, .. } = &field.kind
    {
        let row = area.y + form.selected.saturating_sub(scroll) as u16;
        place_input_cursor(frame, area, row, 20, input, value_width);
    }
}

fn place_input_cursor(
    frame: &mut Frame<'_>,
    area: Rect,
    row: u16,
    value_col: usize,
    input: &TextInput,
    value_width: usize,
) {
    let cursor_x = area
        .x
        .saturating_add((value_col + input.cursor_visual_col(value_width)) as u16);
    if cursor_x < area.x.saturating_add(area.width) {
        frame.set_cursor_position((cursor_x, row));
    }
}

fn field_value_spans(kind: &FormFieldKind, active: bool, value_width: usize) -> Vec<Span<'static>> {
    let bg = if active { row_focus_bg() } else { surface_bg() };
    let text = match kind {
        FormFieldKind::Text(input) => {
            return input.render_spans(
                active,
                t!(app::FORM_EMPTY_PLACEHOLDER).as_ref(),
                false,
                value_width,
                bg,
            );
        }
        FormFieldKind::Number { text, .. } => {
            return text.render_spans(
                active,
                t!(app::FORM_NUMBER_PLACEHOLDER).as_ref(),
                false,
                value_width,
                bg,
            );
        }
        FormFieldKind::Boolean(true) => format!("[x] {}", t!(app::BOOL_TRUE)),
        FormFieldKind::Boolean(false) => format!("[ ] {}", t!(app::BOOL_FALSE)),
        FormFieldKind::Enum { options, selected } => {
            let choice = options.get(*selected).map_or("", |c| c.label.as_str());
            format!("‹ {choice} ›")
        }
        FormFieldKind::MultiSelect {
            options,
            checked,
            cursor,
        } => multi_select_text(options, checked, active.then_some(*cursor)),
    };
    vec![Span::styled(text, Style::default().fg(user_color()).bg(bg))]
}

fn multi_select_text(
    options: &[FormChoiceView],
    checked: &[bool],
    cursor: Option<usize>,
) -> String {
    options
        .iter()
        .enumerate()
        .map(|(idx, choice)| {
            let pointer = if cursor == Some(idx) { ">" } else { "" };
            let mark = if checked.get(idx).copied().unwrap_or(false) {
                "x"
            } else {
                " "
            };
            format!("{pointer}[{mark}] {}", choice.label)
        })
        .collect::<Vec<_>>()
        .join("  ")
}

fn form_footer(form: &FormState) -> std::borrow::Cow<'static, str> {
    if form.confirm_cancel {
        t!(app::FORM_FOOTER_CANCEL)
    } else {
        t!(app::FORM_FOOTER_FIELDS)
    }
}
