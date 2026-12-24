use acpc_protocol::capabilities::HarnessLoginStatus;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use crate::strings::connect;
use crate::tui_app::overlay_state::{RunnerConsent, format_cmd_line};
use crate::tui_app::theme::{
    accent_color, accent_style, err_style, ok_style, text_muted_color, text_muted_style,
    text_strong_style, user_color, warn_style,
};
use crate::tui_app::ui_chrome::{HitMap, HitTarget, button_span, panel_block};

pub(crate) fn render_consent_view(
    frame: &mut Frame<'_>,
    area: Rect,
    consent: &RunnerConsent,
    hit_map: &mut HitMap,
) {
    let block = panel_block(
        t!(connect::CONSENT_TITLE, runner = consent.runner).as_ref(),
        true,
    );
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let cmd = format_cmd_line(&consent.command, &consent.args);
    let mut lines = vec![
        Line::raw(""),
        Line::from(Span::styled(
            t!(
                connect::CONSENT_NOT_FOUND,
                id = consent.id,
                name = consent.name
            ),
            text_strong_style().add_modifier(Modifier::BOLD),
        )),
        Line::raw(""),
        Line::from(Span::styled(
            t!(
                connect::CONSENT_PACKAGE_NOTICE,
                runner = consent.runner,
                package = consent.package
            ),
            warn_style(),
        )),
        Line::from(vec![
            Span::styled(t!(connect::CONSENT_COMMAND_LABEL), text_muted_style()),
            Span::styled(cmd, Style::default().fg(user_color())),
        ]),
    ];
    if !consent.runner_available {
        lines.push(Line::raw(""));
        lines.push(Line::from(Span::styled(
            t!(connect::CONSENT_RUNNER_MISSING, runner = consent.runner),
            err_style(),
        )));
    }
    lines.push(Line::raw(""));
    let btn_y = inner.y + lines.len() as u16;
    let confirm = button_span(t!(connect::CONSENT_CONFIRM).as_ref(), true, accent_color());
    let cancel = button_span(
        t!(connect::CONSENT_CANCEL).as_ref(),
        false,
        text_muted_color(),
    );
    let cw = confirm.content.as_ref().width() as u16;
    let nw = cancel.content.as_ref().width() as u16;
    hit_map.push_target(
        Rect::new(inner.x + 2, btn_y, cw, 1),
        HitTarget::ConnectConsentConfirm,
    );
    hit_map.push_target(
        Rect::new(inner.x + 4 + cw, btn_y, nw, 1),
        HitTarget::ConnectConsentCancel,
    );
    lines.push(Line::from(vec![
        Span::raw("  "),
        confirm,
        Span::raw("  "),
        cancel,
    ]));
    frame.render_widget(Paragraph::new(lines), inner);
}

pub(crate) fn render_connect_login_view(
    frame: &mut Frame<'_>,
    area: Rect,
    harness: &str,
    status: &HarnessLoginStatus,
    hit_map: &mut HitMap,
) {
    let block = panel_block(t!(connect::LOGIN_TITLE, harness = harness).as_ref(), true);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let mut lines = vec![Line::raw("")];
    match status {
        HarnessLoginStatus::Pending => {
            lines.push(Line::raw(t!(connect::LOGIN_STARTING)));
        }
        HarnessLoginStatus::AwaitingUser { url, code, message } => {
            if let Some(url) = url {
                lines.push(Line::from(vec![
                    Span::styled(t!(connect::LOGIN_URL_LABEL), accent_style()),
                    Span::styled(url.clone(), text_strong_style()),
                ]));
            }
            if let Some(code) = code {
                lines.push(Line::from(vec![
                    Span::styled(t!(connect::LOGIN_CODE_LABEL), ok_style()),
                    Span::styled(code.clone(), Style::default().add_modifier(Modifier::BOLD)),
                ]));
            }
            lines.push(Line::raw(""));
            lines.push(Line::from(Span::styled(
                format!("  {message}"),
                text_muted_style(),
            )));
        }
        HarnessLoginStatus::Succeeded { message } => {
            lines.push(Line::from(Span::styled(
                format!("  ✓ {message}"),
                ok_style(),
            )));
        }
        HarnessLoginStatus::Failed { message } => {
            lines.push(Line::from(Span::styled(
                format!("  × {message}"),
                err_style(),
            )));
        }
    }
    lines.push(Line::raw(""));
    let btn_y = inner.y + lines.len() as u16;
    let close = button_span(t!(connect::LOGIN_CLOSE).as_ref(), false, text_muted_color());
    let cw = close.content.as_ref().width() as u16;
    hit_map.push_target(
        Rect::new(inner.x + 2, btn_y, cw, 1),
        HitTarget::CloseOverlay,
    );
    lines.push(Line::from(vec![Span::raw("  "), close]));
    frame.render_widget(Paragraph::new(lines), inner);
}
