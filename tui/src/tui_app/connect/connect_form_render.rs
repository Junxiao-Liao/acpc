use std::borrow::Cow;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use rust_i18n::t;

pub(crate) use super::connect_consent_render::{render_connect_login_view, render_consent_view};
use crate::strings::connect;
use crate::tui_app::markdown::wrap_words;
use crate::tui_app::overlay_state::{HarnessForm, HarnessFormRow};
use crate::tui_app::state::on_one_line;
use crate::tui_app::theme::{
    accent_color, err_color, ok_color, row_focus_bg, surface_bg, text_faint_color,
    text_muted_color, tool_color, warn_color,
};
use crate::tui_app::ui_chrome::{HitMap, HitTarget, button_span, full_row, styled_field_row};

const LABEL_WIDTH: usize = 16;
pub(crate) const FORM_VALUE_OFFSET: u16 = LABEL_WIDTH as u16 + 2;

pub(crate) fn form_input_width(row_width: u16) -> usize {
    usize::from(row_width.saturating_sub(FORM_VALUE_OFFSET + 1)).max(12)
}

pub(crate) fn render_harness_form_view(
    frame: &mut Frame<'_>,
    area: Rect,
    form: &HarnessForm,
    hit_map: &mut HitMap,
) {
    let status = status_lines(form, area.width);
    let status_height = (status.len() as u16).min(area.height / 2);
    let rows_area = Rect {
        height: area.height - status_height,
        ..area
    };
    let rows = form.rows();
    let focused = rows
        .iter()
        .position(|row| *row == form.focused)
        .unwrap_or(0) as u16;
    let scroll = (focused + 1).saturating_sub(rows_area.height);
    for (index, &row) in rows.iter().enumerate() {
        let Some(y) = (index as u16).checked_sub(scroll) else {
            continue;
        };
        if y >= rows_area.height {
            break;
        }
        let place = Rect::new(area.x, area.y + y, area.width, 1);
        hit_map.push_target(place, HitTarget::FormField(index));
        frame.render_widget(form_line(form, row, area.width), place);
        if row == form.focused
            && let Some(input) = form.text_input(row)
        {
            let column = input.cursor_visual_col(form_input_width(area.width)) as u16;
            frame.set_cursor_position((place.x + FORM_VALUE_OFFSET + column, place.y));
        }
    }
    let below_rows = area.y + (rows.len() as u16).min(rows_area.height);
    frame.render_widget(
        Paragraph::new(status),
        Rect::new(area.x, below_rows, area.width, area.bottom() - below_rows),
    );
}

fn form_line(form: &HarnessForm, row: HarnessFormRow, width: u16) -> Line<'static> {
    let focused = form.focused == row;
    let background = if focused {
        row_focus_bg()
    } else {
        surface_bg()
    };
    let plain = |text: Cow<'static, str>, color: Color| {
        vec![Span::styled(
            text,
            Style::default().fg(color).bg(background),
        )]
    };
    let (label, value) = match row {
        HarnessFormRow::LoadModels => {
            let loaded = Some(form.probed_models.len())
                .filter(|count| *count > 0)
                .map_or_default(model_count_label);
            return full_row(
                focused,
                width.into(),
                &t!(connect::LOAD_MODELS),
                &loaded,
                tool_color(),
                text_faint_color(),
            );
        }
        HarnessFormRow::Submit => {
            let button = button_span(&t!(connect::FORM_TITLE_ADD), focused, accent_color());
            return styled_field_row(focused, width.into(), "", 0, vec![button], "");
        }
        HarnessFormRow::Account => {
            let value = if form.fields.consumer_subscription {
                plain(t!(connect::FORM_ACCOUNT_SUBSCRIPTION), warn_color())
            } else {
                plain(t!(connect::FORM_ACCOUNT_API), text_muted_color())
            };
            (connect::FORM_FIELD_ACCOUNT, value)
        }
        HarnessFormRow::Command => (connect::FORM_FIELD_COMMAND, Vec::new()),
        HarnessFormRow::Name => (connect::FORM_FIELD_NAME, Vec::new()),
        HarnessFormRow::DefaultModel => (connect::FORM_FIELD_DEFAULT_MODEL, Vec::new()),
        HarnessFormRow::Login => (connect::FORM_FIELD_LOGIN, Vec::new()),
        HarnessFormRow::Environment => (connect::FORM_FIELD_ENVIRONMENT, Vec::new()),
    };
    let value = form.text_input(row).map_or(value, |input| {
        input.render_spans(
            focused,
            &placeholder(form, row),
            false,
            form_input_width(width),
            background,
        )
    });
    styled_field_row(focused, width.into(), &t!(label), LABEL_WIDTH, value, "")
}

fn placeholder(form: &HarnessForm, row: HarnessFormRow) -> Cow<'static, str> {
    match row {
        HarnessFormRow::Command => t!(connect::FORM_COMMAND_PLACEHOLDER),
        HarnessFormRow::Name => Cow::Owned(form.derived_id()),
        HarnessFormRow::DefaultModel => t!(connect::FORM_MODEL_PLACEHOLDER),
        HarnessFormRow::Login => t!(connect::FORM_LOGIN_PLACEHOLDER),
        HarnessFormRow::Environment => t!(connect::FORM_ENV_PLACEHOLDER),
        HarnessFormRow::Account | HarnessFormRow::LoadModels | HarnessFormRow::Submit => {
            Cow::Borrowed("")
        }
    }
}

pub(crate) fn model_count_label(count: usize) -> String {
    match count {
        0 => t!(connect::NO_MODELS),
        1 => t!(connect::ONE_MODEL),
        count => t!(connect::MODELS, count = count),
    }
    .into_owned()
}

fn status_lines(form: &HarnessForm, width: u16) -> Vec<Line<'static>> {
    let install_page = form
        .install_page
        .as_ref()
        .map(|page| (t!(connect::FORM_NOT_INSTALLED, page = page), warn_color()));
    let status = form.status.as_ref().map(|status| match status {
        Ok(message) => (Cow::Owned(format!("✓ {message}")), ok_color()),
        Err(message) => (
            Cow::Owned(format!("× {}", on_one_line(message))),
            err_color(),
        ),
    });
    install_page
        .into_iter()
        .chain(status)
        .flat_map(|(text, color)| {
            let rows = wrap_words(&text, usize::from(width).saturating_sub(4).max(8));
            std::iter::once(Line::default()).chain(
                rows.into_iter()
                    .map(move |row| Line::styled(format!("  {}", row.text), color)),
            )
        })
        .collect()
}
