use acpc_protocol::capabilities::HarnessLoginStatus;
use acpc_protocol::hidden_characters::spell_out_hidden_characters;
use ratatui::Frame;
use ratatui::layout::{Margin, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use rust_i18n::t;

use crate::strings::connect;
use crate::tui_app::markdown::wrap_text;
use crate::tui_app::overlay_state::{RunnerConsent, format_cmd_line};
use crate::tui_app::theme::{
    accent_style, err_style, ok_style, text_muted_style, text_strong_style, user_color, warn_style,
};

const SIDE_MARGIN: u16 = 2;

type StyledText = (String, Style);

pub(crate) fn render_consent_view(frame: &mut Frame<'_>, area: Rect, consent: &RunnerConsent) {
    let command = format_cmd_line(&consent.command, &consent.args);
    let command = (
        format!("$ {}", spell_out_hidden_characters(&command)),
        Style::default().fg(user_color()),
    );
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
    render_message_panel(frame, area, texts);
}

pub(crate) fn render_connect_login_view(
    frame: &mut Frame<'_>,
    area: Rect,
    status: &HarnessLoginStatus,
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
                .chain(url.clone().map(|url| (url, accent_style())))
                .chain(explanation)
                .collect()
        }
        HarnessLoginStatus::Succeeded { message } => vec![(format!("✓ {message}"), ok_style())],
        HarnessLoginStatus::Failed { message } => vec![(format!("× {message}"), err_style())],
    };
    render_message_panel(frame, area, texts);
}

fn strong() -> Style {
    text_strong_style().add_modifier(Modifier::BOLD)
}

fn render_message_panel(frame: &mut Frame<'_>, area: Rect, texts: Vec<StyledText>) {
    let inner = area.inner(Margin::new(SIDE_MARGIN, 1));
    let width = usize::from(inner.width).max(8);
    let mut lines = texts
        .into_iter()
        .flat_map(|(text, style)| {
            wrap_text(&text, width)
                .into_iter()
                .map(move |row| Line::from(Span::styled(row, style)))
        })
        .collect::<Vec<_>>();
    if lines.len() > usize::from(inner.height) {
        let shown_rows = usize::from(inner.height).saturating_sub(1);
        let hidden_rows = lines.split_off(shown_rows).len();
        let notice = t!(connect::ROWS_NEED_A_TALLER_WINDOW, rows = hidden_rows);
        lines.push(Line::styled(notice, warn_style()));
    }
    frame.render_widget(Paragraph::new(lines), inner);
}
