use std::borrow::Cow;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;
use uuid::Uuid;

use crate::remote_bridge::BridgeStatus;
use crate::strings::bridge;
use crate::tui_app::bridge_overlay::{
    BridgeButton, BridgeField, BridgeOverlay, BridgeSlot, BridgeView, session_link,
};
use crate::tui_app::markdown::wrap_words;
use crate::tui_app::state::on_one_line;
use crate::tui_app::theme::{
    accent_color, err_color, err_style, row_focus_bg, surface_bg, text_strong_style, warn_color,
};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, button_span, render_dock_chrome, styled_field_row,
};

const LABEL_WIDTH: usize = 14;
const ROWS_AROUND_CONTENT: usize = 4;
pub(crate) const BRIDGE_VALUE_OFFSET: u16 = LABEL_WIDTH as u16 + 2;

pub(crate) fn bridge_input_width(row_width: u16) -> usize {
    usize::from(row_width.saturating_sub(BRIDGE_VALUE_OFFSET + 1)).max(12)
}

pub(crate) fn render_bridge_dock(
    frame: &mut Frame<'_>,
    area: Rect,
    ov: &BridgeOverlay,
    session: Option<Uuid>,
    hit_map: &mut HitMap,
) {
    let error_lines = error_lines(&ov.error, area.width as usize);
    let confirm_lines = confirm_forget_lines(ov.pending_forget, area.width as usize);
    let saved_lines = if ov.view == BridgeView::SavedSignIn {
        saved_sign_in_lines(ov, session, area.width)
    } else {
        Vec::new()
    };
    let button_row_count = button_lines_preview(ov, area.width).len();
    let rows = saved_lines.len()
        + ov.fields().len()
        + confirm_lines.len()
        + button_row_count
        + ROWS_AROUND_CONTENT.saturating_sub(1)
        + error_lines.len();
    let hint = dock_hint(ov);
    let inner = render_dock_chrome(
        frame,
        area,
        rows as u16,
        &t!(bridge::DOCK_TITLE, state = bridge_state(ov)),
        hint.as_ref(),
        hit_map,
    );
    let mut lines = saved_lines;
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
    lines.extend(confirm_lines);
    let button_y = inner.y + lines.len() as u16;
    lines.extend(button_lines(ov, inner.x, button_y, inner.width, hit_map));
    lines.extend(error_lines);
    frame.render_widget(Paragraph::new(lines), inner);
}

fn dock_hint(ov: &BridgeOverlay) -> Cow<'static, str> {
    if ov.pending_forget {
        return t!(bridge::CONFIRM_FORGET_HINT);
    }
    match ov.view {
        BridgeView::SavedSignIn => t!(bridge::DOCK_HINT_BUTTONS),
        BridgeView::PasswordForm | BridgeView::TokenForm => {
            let on_button = matches!(ov.focused_slot(), Some(BridgeSlot::Button(_)));
            match (on_button, ov.has_saved_sign_in) {
                (true, true) => t!(bridge::DOCK_HINT_FORM_BUTTONS_BACK),
                (true, false) => t!(bridge::DOCK_HINT_FORM_BUTTONS),
                (false, true) => t!(bridge::DOCK_HINT_FIELD_BACK),
                (false, false) => t!(bridge::DOCK_HINT),
            }
        }
    }
}

fn confirm_forget_lines(pending: bool, width: usize) -> Vec<Line<'static>> {
    if !pending {
        return Vec::new();
    }
    wrap_words(
        t!(bridge::CONFIRM_FORGET_PROMPT).as_ref(),
        width.saturating_sub(4).max(8),
    )
    .into_iter()
    .map(|row| {
        Line::from(Span::styled(
            format!("  {}", row.text),
            Style::default()
                .fg(err_color())
                .add_modifier(Modifier::BOLD),
        ))
    })
    .collect()
}

fn field_line(
    ov: &BridgeOverlay,
    field: BridgeField,
    is_focused: bool,
    width: u16,
) -> Line<'static> {
    let (label, placeholder) = match field {
        BridgeField::WebAddress => (
            t!(bridge::FIELD_WEB_ADDRESS),
            t!(bridge::WEB_ADDRESS_EXAMPLE),
        ),
        BridgeField::Name => (t!(bridge::FIELD_NAME), Cow::Borrowed("")),
        BridgeField::Password => (t!(bridge::FIELD_PASSWORD), Cow::Borrowed("")),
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
            matches!(field, BridgeField::Token | BridgeField::Password),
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

fn button_lines_preview(ov: &BridgeOverlay, max_width: u16) -> Vec<Line<'static>> {
    let mut dummy = HitMap::default();
    button_lines(ov, 0, 0, max_width, &mut dummy)
}

fn button_lines(
    ov: &BridgeOverlay,
    x: u16,
    y: u16,
    max_width: u16,
    hit_map: &mut HitMap,
) -> Vec<Line<'static>> {
    let limit = usize::from(max_width).max(12);
    let mut rows = Vec::new();
    let mut spans = vec![Span::raw("  ")];
    let mut used = 2usize;
    let mut row_index = 0u16;
    for &button in ov.buttons() {
        let color = match button {
            BridgeButton::Disconnect | BridgeButton::Forget => warn_color(),
            _ => accent_color(),
        };
        let is_focused = ov.focused_slot() == Some(BridgeSlot::Button(button));
        let span = button_span(ov.button_label(button).as_ref(), is_focused, color);
        let width = span.content.as_ref().width();
        if used > 2 && used + width > limit {
            rows.push(Line::from(spans));
            spans = vec![Span::raw("  ")];
            used = 2;
            row_index += 1;
        }
        hit_map.push_target(
            Rect::new(x + used as u16, y + row_index, width as u16, 1),
            HitTarget::BridgeButton(button),
        );
        used += width;
        spans.push(span);
    }
    rows.push(Line::from(spans));
    rows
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

fn bridge_state(ov: &BridgeOverlay) -> Cow<'static, str> {
    match &ov.status {
        Some(status) => status.label(),
        None if ov.enabled => t!(bridge::STATE_WAITS_FOR_SESSION),
        None => t!(bridge::STATE_OFF),
    }
}

fn saved_sign_in_lines(
    ov: &BridgeOverlay,
    session: Option<Uuid>,
    width: u16,
) -> Vec<Line<'static>> {
    let origin = ov.web_address.value();
    let link = session
        .filter(|_| ov.status == Some(BridgeStatus::Connected))
        .map(|session| session_link(origin, session));
    let address = match link {
        Some(link) => (t!(bridge::FIELD_THIS_SESSION), link),
        None => (t!(bridge::FIELD_WEB_ADDRESS), origin.to_owned()),
    };
    let name = Some(ov.name.value().to_owned())
        .filter(|name| !name.is_empty())
        .map(|name| (t!(bridge::FIELD_NAME), name));
    std::iter::once(address)
        .chain(name)
        .flat_map(|(label, value)| saved_value_lines(&label, &value, width))
        .collect()
}

fn saved_value_lines(label: &str, value: &str, width: u16) -> Vec<Line<'static>> {
    wrap_words(value, bridge_input_width(width))
        .into_iter()
        .enumerate()
        .map(|(index, row)| {
            styled_field_row(
                false,
                usize::from(width),
                if index == 0 { label } else { "" },
                LABEL_WIDTH,
                vec![Span::styled(row.text, text_strong_style())],
                "",
            )
        })
        .collect()
}
