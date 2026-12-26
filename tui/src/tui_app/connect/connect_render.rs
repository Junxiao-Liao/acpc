use std::borrow::Cow;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use rust_i18n::t;

use super::connect_configured_render::render_configured_pane;
use super::connect_registry_render::render_registry_pane;
use crate::strings::{app, connect};
use crate::tui_app::connect_form_render::{
    render_connect_login_view, render_consent_view, render_harness_form_view,
};
use crate::tui_app::connect_state::{ConnectPane, ConnectScreen};
use crate::tui_app::markdown::wrap_words;
use crate::tui_app::render::{pending_op_status, spinner_frame, unscoped_pending_op};
use crate::tui_app::state::{TuiState, on_one_line};
use crate::tui_app::theme::{
    accent_color, accent_style, err_color, ok_color, text_faint_color, text_muted_style,
};
use crate::tui_app::ui_chrome::{
    DividerId, DividerMetrics, HitMap, HitTarget, render_divider, render_screen_chrome, toast_color,
};

pub(crate) fn render_connect_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    connect: &ConnectScreen,
    hit_map: &mut HitMap,
) {
    let crumb = if connect.first_run {
        t!(connect::BREADCRUMB_FIRST_RUN)
    } else {
        t!(connect::BREADCRUMB)
    };
    let breadcrumbs: &[&str] = &["acpc", crumb.as_ref()];
    let right_spans = connect_header_status(state, connect).into_iter().collect();
    let hints = build_connect_hints(connect);
    let body = render_screen_chrome(frame, area, breadcrumbs, right_spans, &hints, hit_map);
    if body.height < 4 || body.width < 20 {
        return;
    }

    let status_lines = connect_status_lines(state, connect, body);
    let [content_area, status_area] = Layout::vertical([
        Constraint::Min(3),
        Constraint::Length(status_lines.len() as u16),
    ])
    .areas(body);

    if let Some(consent) = &connect.pending_consent {
        render_consent_view(frame, content_area, consent, hit_map);
    } else if let Some((harness, status)) = &connect.login {
        render_connect_login_view(frame, content_area, harness, status, hit_map);
    } else if let Some(form) = &connect.form {
        render_harness_form_view(frame, content_area, state, form, hit_map);
    } else {
        render_connect_panes(frame, content_area, state, connect, hit_map);
    }

    frame.render_widget(Paragraph::new(status_lines), status_area);
}

fn connect_status_lines(
    state: &TuiState,
    connect: &ConnectScreen,
    body: Rect,
) -> Vec<Line<'static>> {
    let (status, color) = match unscoped_pending_op(state) {
        Some(op) => (pending_op_status(state, op), accent_color()),
        None if connect.status_is_error => (connect.status.clone(), err_color()),
        None => (connect.status.clone(), ok_color()),
    };
    status
        .lines()
        .flat_map(|line| wrap_words(line, body.width.saturating_sub(4).max(1) as usize))
        .take(usize::from(body.height / 2))
        .map(|line| {
            Line::from(Span::styled(
                format!("  {}", line.text),
                Style::default().fg(color),
            ))
        })
        .collect()
}

fn connect_header_status(state: &TuiState, connect: &ConnectScreen) -> Option<Span<'static>> {
    if connect.loading {
        return Some(Span::styled(
            t!(connect::LOADING_CLIENTS, spin = spinner_frame(state)),
            accent_style().add_modifier(Modifier::BOLD),
        ));
    }
    if let Some(toast) = state
        .notifications
        .toast
        .as_ref()
        .filter(|toast| toast.message != on_one_line(&connect.status))
    {
        return Some(Span::styled(
            format!("{} ", toast.message),
            Style::default().fg(toast_color(toast.kind)),
        ));
    }
    (!connect.configured.is_empty()).then(|| {
        Span::styled(
            t!(connect::CLIENT_COUNT, count = connect.configured.len()),
            text_muted_style(),
        )
    })
}

type ConnectHint = (&'static str, Cow<'static, str>, Option<HitTarget>);

fn build_connect_hints(connect: &ConnectScreen) -> Vec<ConnectHint> {
    if connect.pending_consent.is_some() {
        consent_hints()
    } else if let Some((_, status)) = &connect.login {
        vec![if status.finished() {
            close_hint()
        } else {
            cancel_hint()
        }]
    } else if connect.form.is_some() {
        harness_form_hints()
    } else if connect.filtering {
        vec![("Enter", t!(app::HINT_APPLY_FILTER), None), cancel_hint()]
    } else {
        match connect.active_pane {
            ConnectPane::Configured => configured_pane_hints(),
            ConnectPane::Registry => registry_pane_hints(),
        }
    }
}

fn close_hint() -> ConnectHint {
    ("Esc", t!(app::HINT_CLOSE), Some(HitTarget::CloseOverlay))
}

fn cancel_hint() -> ConnectHint {
    ("Esc", t!(app::HINT_CANCEL), Some(HitTarget::CloseOverlay))
}

fn consent_hints() -> Vec<ConnectHint> {
    vec![
        (
            "Enter/y",
            t!(app::HINT_CONFIRM),
            Some(HitTarget::ConnectConsentConfirm),
        ),
        (
            "Esc/n",
            t!(app::HINT_CANCEL),
            Some(HitTarget::ConnectConsentCancel),
        ),
    ]
}

fn harness_form_hints() -> Vec<ConnectHint> {
    vec![
        ("↑↓", t!(app::HINT_MOVE), None),
        ("←→", t!(app::HINT_CURSOR_BUTTON), None),
        (
            "Enter",
            t!(app::HINT_NEXT_SAVE),
            Some(HitTarget::FormSaveButton),
        ),
        (
            "Esc",
            t!(app::HINT_CANCEL),
            Some(HitTarget::FormCancelButton),
        ),
    ]
}

fn configured_pane_hints() -> Vec<ConnectHint> {
    vec![
        ("Enter", t!(app::HINT_ACTIVATE), None),
        ("e", t!(app::HINT_EDIT), None),
        ("l", t!(app::HINT_LOGIN), None),
        ("p", t!(app::HINT_PROBE), None),
        ("Del", t!(app::HINT_DELETE), None),
        ("←→", t!(app::HINT_PANE), None),
        close_hint(),
    ]
}

fn registry_pane_hints() -> Vec<ConnectHint> {
    vec![
        ("Enter", t!(app::HINT_ADD_CLIENT), None),
        ("/", t!(app::HINT_FILTER), None),
        ("←→", t!(app::HINT_PANE), None),
        close_hint(),
    ]
}

fn render_connect_panes(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    connect: &ConnectScreen,
    hit_map: &mut HitMap,
) {
    if area.width >= 96 {
        let pct = state.viewport.connect_split_pct.clamp(30, 70);
        let left_w = ((area.width as u32 * pct as u32) / 100).max(28) as u16;
        let divider_x = area.x + left_w;
        let right_w = area.width.saturating_sub(left_w + 1);
        let left_area = Rect::new(area.x, area.y, left_w, area.height);
        let div_area = Rect::new(divider_x, area.y, 1, area.height);
        let right_area = Rect::new(divider_x + 1, area.y, right_w, area.height);

        render_configured_pane(frame, left_area, state, connect, hit_map);
        let div_active = state.viewport.active_divider_drag == Some(DividerId::ConnectSplit);
        render_divider(frame, div_area, div_active);
        hit_map.push_divider(DividerMetrics {
            id: DividerId::ConnectSplit,
            rect: div_area,
            container: area,
        });
        render_registry_pane(frame, right_area, state, connect, hit_map);
    } else {
        let top_h = ((area.height as u32 * 48) / 100) as u16;
        let configured_area = Rect::new(area.x, area.y, area.width, top_h);
        let rule_y = area.y.saturating_add(top_h);
        let registry_area = Rect::new(
            area.x,
            rule_y.saturating_add(1),
            area.width,
            area.height.saturating_sub(top_h + 1),
        );
        render_configured_pane(frame, configured_area, state, connect, hit_map);
        if rule_y < area.y.saturating_add(area.height) {
            frame.render_widget(
                Paragraph::new(Span::styled(
                    "─".repeat(area.width as usize),
                    Style::default().fg(text_faint_color()),
                )),
                Rect::new(area.x, rule_y, area.width, 1),
            );
        }
        render_registry_pane(frame, registry_area, state, connect, hit_map);
    }
}

pub(super) fn render_pane_header(frame: &mut Frame<'_>, area: Rect, title: &str, focused: bool) {
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                if focused { "● " } else { "  " },
                Style::default()
                    .fg(if focused {
                        accent_color()
                    } else {
                        text_faint_color()
                    })
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                title.to_owned(),
                if focused {
                    accent_style().add_modifier(Modifier::BOLD)
                } else {
                    text_muted_style()
                },
            ),
        ])),
        area,
    );
}
