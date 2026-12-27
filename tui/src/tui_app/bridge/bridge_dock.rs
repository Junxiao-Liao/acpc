use std::borrow::Cow;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use crate::remote_bridge::BridgeStatus;
use crate::strings::bridge;
use crate::tui_app::bridge_overlay::{BridgeButton, BridgeField, BridgeOverlay, BridgeSlot};
use crate::tui_app::markdown::wrap_words;
use crate::tui_app::state::on_one_line;
use crate::tui_app::theme::{accent_color, err_style, row_focus_bg, surface_bg, warn_color};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, button_span, render_dock_chrome, styled_field_row,
};

const LABEL_WIDTH: usize = 7;
const ROWS_AROUND_FIELDS: usize = 4;
pub(crate) const BRIDGE_VALUE_OFFSET: u16 = LABEL_WIDTH as u16 + 2;

pub(crate) fn bridge_input_width(row_width: u16) -> usize {
    usize::from(row_width.saturating_sub(BRIDGE_VALUE_OFFSET + 1)).max(12)
}

pub(crate) fn render_bridge_dock(
    frame: &mut Frame<'_>,
    area: Rect,
    ov: &BridgeOverlay,
    status: Option<&BridgeStatus>,
    hit_map: &mut HitMap,
) {
    let error_lines = error_lines(&ov.error, area.width as usize);
    let rows = ov.fields().len() + ROWS_AROUND_FIELDS + error_lines.len();
    let inner = render_dock_chrome(
        frame,
        area,
        rows as u16,
        &t!(bridge::DOCK_TITLE, state = bridge_state(ov, status)),
        t!(bridge::DOCK_HINT).as_ref(),
        hit_map,
    );
    let mut lines = Vec::new();
    for field in ov.fields() {
        let row = Rect::new(inner.x, inner.y + lines.len() as u16, inner.width, 1);
        let is_focused = ov.focused_slot() == Some(BridgeSlot::Field(*field));
        lines.push(field_line(ov, *field, is_focused, inner.width));
        hit_map.push_target(row, HitTarget::BridgeField(*field));
        if is_focused {
            place_cursor(frame, row, ov, *field);
        }
    }
    lines.push(Line::raw(""));
    let button_y = inner.y + lines.len() as u16;
    lines.push(button_line(ov, inner.x, button_y, hit_map));
    lines.extend(error_lines);
    frame.render_widget(Paragraph::new(lines), inner);
}

fn field_line(
    ov: &BridgeOverlay,
    field: BridgeField,
    is_focused: bool,
    width: u16,
) -> Line<'static> {
    let (label, placeholder) = match field {
        BridgeField::Host => (t!(bridge::FIELD_HOST), t!(bridge::HOST_PLACEHOLDER)),
        BridgeField::Email => (t!(bridge::FIELD_EMAIL), t!(bridge::EMAIL_PLACEHOLDER)),
        BridgeField::Code => (t!(bridge::FIELD_CODE), t!(bridge::CODE_PLACEHOLDER)),
        BridgeField::Token => (t!(bridge::FIELD_TOKEN), t!(bridge::TOKEN_PLACEHOLDER)),
    };
    let background = if is_focused {
        row_focus_bg()
    } else {
        surface_bg()
    };
    styled_field_row(
        is_focused,
        usize::from(width),
        label.as_ref(),
        LABEL_WIDTH,
        ov.input(field).render_spans(
            is_focused,
            placeholder.as_ref(),
            field == BridgeField::Token,
            bridge_input_width(width),
            background,
        ),
        "",
    )
}

fn place_cursor(frame: &mut Frame<'_>, row: Rect, ov: &BridgeOverlay, field: BridgeField) {
    let column = ov
        .input(field)
        .cursor_visual_col(bridge_input_width(row.width)) as u16;
    let cursor_x = row.x.saturating_add(BRIDGE_VALUE_OFFSET + column);
    if cursor_x < row.right() {
        frame.set_cursor_position((cursor_x, row.y));
    }
}

fn button_line(ov: &BridgeOverlay, x: u16, y: u16, hit_map: &mut HitMap) -> Line<'static> {
    let mut spans = vec![Span::raw("  ")];
    let mut button_x = x + 2;
    for button in ov.buttons() {
        let color = match button {
            BridgeButton::Disconnect | BridgeButton::Forget => warn_color(),
            _ => accent_color(),
        };
        let is_focused = ov.focused_slot() == Some(BridgeSlot::Button(button));
        let span = button_span(ov.button_label(button).as_ref(), is_focused, color);
        let width = span.content.as_ref().width() as u16;
        hit_map.push_target(
            Rect::new(button_x, y, width, 1),
            HitTarget::BridgeButton(button),
        );
        button_x += width;
        spans.push(span);
    }
    Line::from(spans)
}

fn error_lines(error: &str, width: usize) -> Vec<Line<'static>> {
    if error.is_empty() {
        return Vec::new();
    }
    wrap_words(&on_one_line(error), width.saturating_sub(4).max(8))
        .into_iter()
        .enumerate()
        .map(|(index, row)| {
            let marker = if index == 0 { "  × " } else { "    " };
            Line::styled(format!("{marker}{}", row.text), err_style())
        })
        .collect()
}

fn bridge_state(ov: &BridgeOverlay, status: Option<&BridgeStatus>) -> Cow<'static, str> {
    match status {
        Some(status) => status.label(),
        None if ov.enabled => t!(bridge::STATE_WAITS_FOR_SESSION),
        None => t!(bridge::STATE_OFF),
    }
}
