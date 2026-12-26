use acpc_protocol::capabilities::HarnessLoginStatus;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use crate::strings::connect;
use crate::tui_app::markdown::wrap_text;
use crate::tui_app::overlay_state::{RunnerConsent, format_cmd_line};
use crate::tui_app::theme::{
    accent_color, accent_style, err_style, ok_style, text_muted_color, text_muted_style,
    text_strong_style, user_color, warn_style,
};
use crate::tui_app::ui_chrome::{HitMap, HitTarget, button_span};

const SIDE_MARGIN: u16 = 2;

type StyledText = (String, Style);

pub(crate) fn render_consent_view(
    frame: &mut Frame<'_>,
    area: Rect,
    consent: &RunnerConsent,
    hit_map: &mut HitMap,
) {
    let command = format_cmd_line(&consent.command, &consent.args);
    let command = (format!("$ {command}"), Style::default().fg(user_color()));
    let texts = match &consent.package {
        None => vec![command],
        Some(package) => {
            let notice = t!(
                connect::CONSENT_PACKAGE_NOTICE,
                runner = package.runner,
                package = package.name
            );
            let missing_runner = (!package.runner_available).then(|| {
                let warning = t!(connect::CONSENT_RUNNER_MISSING, runner = package.runner);
                (warning.into_owned(), err_style())
            });
            [(notice.into_owned(), warn_style()), command]
                .into_iter()
                .chain(missing_runner)
                .collect()
        }
    };
    let buttons = [
        (
            button_span(t!(connect::CONSENT_CONFIRM).as_ref(), true, accent_color()),
            HitTarget::ConnectConsentConfirm,
        ),
        (
            button_span(
                t!(connect::CONSENT_CANCEL).as_ref(),
                false,
                text_muted_color(),
            ),
            HitTarget::ConnectConsentCancel,
        ),
    ];
    let title = t!(connect::CONSENT_TITLE, name = consent.name);
    render_message_panel(frame, area, &title, texts, buttons, hit_map);
}

pub(crate) fn render_connect_login_view(
    frame: &mut Frame<'_>,
    area: Rect,
    harness: &str,
    status: &HarnessLoginStatus,
    hit_map: &mut HitMap,
) {
    let texts = match status {
        HarnessLoginStatus::Pending => {
            vec![(t!(connect::LOGIN_STARTING).into_owned(), text_muted_style())]
        }
        HarnessLoginStatus::AwaitingUser { url, code, message } => {
            let labelled = |label: &str, value: &Option<String>, style: Style| {
                value
                    .iter()
                    .flat_map(|value| [(t!(label).into_owned(), style), (value.clone(), strong())])
                    .collect::<Vec<_>>()
            };
            let already_shown = [url, code]
                .into_iter()
                .flatten()
                .any(|shown| message.contains(shown.as_str()));
            let explanation = (!already_shown).then(|| (message.clone(), text_muted_style()));
            labelled(connect::LOGIN_CODE_LABEL, code, ok_style())
                .into_iter()
                .chain(labelled(connect::LOGIN_URL_LABEL, url, accent_style()))
                .chain(explanation)
                .collect()
        }
        HarnessLoginStatus::Succeeded { message } => vec![(format!("✓ {message}"), ok_style())],
        HarnessLoginStatus::Failed { message } => vec![(format!("× {message}"), err_style())],
    };
    let leave = if status.finished() {
        connect::LOGIN_CLOSE
    } else {
        connect::LOGIN_CANCEL
    };
    let close = (
        button_span(t!(leave).as_ref(), false, text_muted_color()),
        HitTarget::CloseOverlay,
    );
    let title = t!(connect::LOGIN_TITLE, harness = harness);
    render_message_panel(frame, area, &title, texts, [close], hit_map);
}

fn strong() -> Style {
    text_strong_style().add_modifier(Modifier::BOLD)
}

fn render_message_panel<const BUTTONS: usize>(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    texts: Vec<StyledText>,
    buttons: [(Span<'static>, HitTarget); BUTTONS],
    hit_map: &mut HitMap,
) {
    let width = usize::from(area.width.saturating_sub(2 * SIDE_MARGIN)).max(8);
    let rows = |(text, style): StyledText| {
        wrap_text(&text, width)
            .into_iter()
            .map(move |row| Line::from(Span::styled(row, style)))
    };
    let mut lines = rows((title.to_owned(), strong()))
        .chain([Line::default()])
        .chain(texts.into_iter().flat_map(rows))
        .collect::<Vec<_>>();
    let [_, text_area, _, button_area, _] = Layout::vertical([
        Constraint::Max(1),
        Constraint::Max(lines.len() as u16),
        Constraint::Max(1),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .horizontal_margin(SIDE_MARGIN)
    .areas(area);
    if lines.len() > usize::from(text_area.height) {
        let shown_rows = usize::from(text_area.height).saturating_sub(1);
        let hidden_rows = lines.split_off(shown_rows).len();
        let notice = t!(connect::ROWS_NEED_A_TALLER_WINDOW, rows = hidden_rows);
        lines.push(Line::styled(notice, warn_style()));
    }
    frame.render_widget(Paragraph::new(lines), text_area);
    let mut left = button_area.x;
    for (button, target) in buttons {
        let width = button.content.width() as u16;
        let place = Rect::new(left, button_area.y, width, 1).intersection(button_area);
        frame.render_widget(button, place);
        hit_map.push_target(place, target);
        left += width + 2;
    }
}
