use std::borrow::Cow;

use crossterm::event::KeyCode;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use rust_i18n::t;

use super::connect_configured_render::render_configured_pane;
use super::connect_registry_render::render_registry_pane;
use crate::strings::{app, connect};
use crate::tui_app::background::PendingOpKind;
use crate::tui_app::connect_form_render::{
    render_connect_login_view, render_consent_view, render_harness_form_view,
};
use crate::tui_app::connect_state::{ConnectPane, ConnectScreen};
use crate::tui_app::markdown::wrap_words;
use crate::tui_app::overlay_state::{HarnessForm, HarnessFormRow, SetupTab};
use crate::tui_app::render::{pending_op_status, spinner_frame};
use crate::tui_app::render_overlays::render_setup_tab_chrome;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    accent_color, accent_style, err_color, ok_color, text_faint_color, text_muted_style,
};
use crate::tui_app::ui_chrome::{
    DividerId, DividerMetrics, HitMap, HitTarget, render_divider, render_screen_chrome,
};

pub(crate) fn render_connect_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    connect: &ConnectScreen,
    hit_map: &mut HitMap,
) {
    let second = opened_step(connect);
    let loading = connect.loading.then(|| {
        Span::styled(
            t!(connect::LOADING, spin = spinner_frame(state)),
            accent_style().add_modifier(Modifier::BOLD),
        )
    });
    let hints = key_hints(state, connect);
    let body = if let Some(step) = second.as_deref() {
        let first = t!(connect::TAB_HARNESSES);
        let breadcrumbs = ["acpc", first.as_ref(), step];
        render_screen_chrome(
            frame,
            area,
            &breadcrumbs,
            loading.into_iter().collect(),
            &hints,
            hit_map,
        )
    } else {
        let right = loading
            .or_else(|| {
                (connect.first_run && connect.configured.is_empty())
                    .then(|| Span::styled(t!(connect::BREADCRUMB_FIRST_RUN), text_muted_style()))
            })
            .into_iter()
            .collect();
        render_setup_tab_chrome(frame, area, SetupTab::Harnesses, right, &hints, hit_map)
    };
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
        render_consent_view(frame, content_area, consent);
    } else if let Some((_, status)) = &connect.login {
        render_connect_login_view(frame, content_area, status);
    } else if let Some(form) = &connect.form {
        render_harness_form_view(frame, content_area, form, hit_map);
    } else {
        render_connect_panes(frame, content_area, state, connect, hit_map);
    }

    frame.render_widget(Paragraph::new(status_lines), status_area);
}

fn opened_step(connect: &ConnectScreen) -> Option<Cow<'_, str>> {
    if let Some(consent) = &connect.pending_consent {
        return Some(t!(connect::CONSENT_TITLE, name = consent.name));
    }
    if let Some((harness, _)) = &connect.login {
        return Some(t!(connect::LOGIN_TITLE, harness = harness));
    }
    let form = connect.form.as_ref()?;
    Some(match &form.saved {
        Some(saved) => Cow::Borrowed(saved.id.as_str()),
        None => t!(connect::FORM_TITLE_ADD),
    })
}

fn connect_status_lines(
    state: &TuiState,
    connect: &ConnectScreen,
    body: Rect,
) -> Vec<Line<'static>> {
    let running = state
        .notifications
        .pending_op
        .as_ref()
        .filter(|op| op.kind != PendingOpKind::LoadingSetup);
    let (status, color) = match running {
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

type KeyHint = (&'static str, Cow<'static, str>, Option<HitTarget>);

fn hint(key: &'static str, label: &'static str, code: KeyCode) -> KeyHint {
    (key, t!(label), Some(HitTarget::PressKey(code)))
}

fn escape_hint(label: &'static str) -> KeyHint {
    ("Esc", t!(label), Some(HitTarget::CloseOverlay))
}

fn key_hints(state: &TuiState, connect: &ConnectScreen) -> Vec<KeyHint> {
    let enter = |label: &'static str| hint("Enter", label, KeyCode::Enter);
    if connect.pending_consent.is_some() {
        return vec![enter(app::HINT_ADD), escape_hint(app::HINT_CANCEL)];
    }
    if let Some((_, status)) = &connect.login {
        let leave = if status.finished() {
            app::HINT_CLOSE
        } else {
            app::HINT_CANCEL
        };
        return vec![escape_hint(leave)];
    }
    if let Some(form) = &connect.form {
        return form_key_hints(form);
    }
    if connect.pending_delete.is_some() {
        return vec![
            hint("y", app::HINT_DELETE, KeyCode::Char('y')),
            ("n/Esc", t!(app::HINT_CANCEL), Some(HitTarget::CloseOverlay)),
        ];
    }
    let hints = match connect.active_pane {
        _ if connect.filtering => registry_row_hint(connect).into_iter().collect(),
        ConnectPane::Configured => configured_pane_hints(state, connect),
        ConnectPane::Registry => registry_pane_hints(connect),
    };
    let leave = if !connect.filter.is_empty() {
        app::HINT_CLEAR_SEARCH
    } else if connect.filtering {
        app::HINT_CANCEL
    } else if connect.first_run && connect.configured.is_empty() {
        app::HINT_QUIT
    } else {
        app::HINT_CLOSE
    };
    let tab_hint = (!connect.filtering).then(|| hint("Tab", app::HINT_TABS, KeyCode::Tab));
    tab_hint
        .into_iter()
        .chain(hints)
        .chain([escape_hint(leave)])
        .collect()
}

fn form_key_hints(form: &HarnessForm) -> Vec<KeyHint> {
    let adds = form.saved.is_none();
    let enter = match form.focused {
        HarnessFormRow::DefaultModel if !form.probed_models.is_empty() => app::HINT_SELECT,
        HarnessFormRow::LoadModels => app::HINT_LOAD,
        HarnessFormRow::Account => app::HINT_CHANGE,
        HarnessFormRow::Submit => app::HINT_ADD,
        _ => app::HINT_NEXT,
    };
    let change = (form.focused == HarnessFormRow::Account)
        .then(|| hint("←→", app::HINT_CHANGE, KeyCode::Right));
    let leave = if adds {
        app::HINT_CANCEL
    } else if form.refused {
        app::HINT_DISCARD
    } else if form.has_edits() {
        app::HINT_SAVE_CLOSE
    } else {
        app::HINT_CLOSE
    };
    [("↑↓", t!(app::HINT_MOVE), None)]
        .into_iter()
        .chain(change)
        .chain([hint("Enter", enter, KeyCode::Enter), escape_hint(leave)])
        .collect()
}

fn configured_pane_hints(state: &TuiState, connect: &ConnectScreen) -> Vec<KeyHint> {
    let enter = |label: &'static str| hint("Enter", label, KeyCode::Enter);
    let row_hints = match (connect.left_selected, connect.selected_configured()) {
        (0, _) => vec![
            enter(app::HINT_ADD),
            hint("s", app::HINT_SYNC, KeyCode::Char('s')),
        ],
        (1, _) => vec![
            enter(app::HINT_SYNC),
            hint("n", app::HINT_ADD, KeyCode::Char('n')),
        ],
        (_, None) => vec![
            hint("n", app::HINT_ADD, KeyCode::Char('n')),
            hint("s", app::HINT_SYNC, KeyCode::Char('s')),
        ],
        (_, Some((id, harness))) => {
            let switch = (state.session.harness != *id).then(|| enter(app::HINT_USE));
            let login = harness
                .login
                .as_ref()
                .map(|_| hint("l", app::HINT_LOGIN, KeyCode::Char('l')));
            switch
                .into_iter()
                .chain([hint("e", app::HINT_EDIT, KeyCode::Char('e'))])
                .chain(login)
                .chain([
                    hint("p", app::HINT_LOAD_MODELS, KeyCode::Char('p')),
                    hint("n", app::HINT_ADD, KeyCode::Char('n')),
                    hint("s", app::HINT_SYNC, KeyCode::Char('s')),
                    hint("Del", app::HINT_DELETE, KeyCode::Delete),
                ])
                .collect()
        }
    };
    row_hints
        .into_iter()
        .chain([hint("→", app::HINT_REGISTRY, KeyCode::Right)])
        .collect()
}

fn registry_pane_hints(connect: &ConnectScreen) -> Vec<KeyHint> {
    let back = hint("←", app::HINT_CONFIGURED, KeyCode::Left);
    if connect.registry_synced_at_ms.is_none() {
        return vec![
            hint("s", app::HINT_SYNC, KeyCode::Char('s')),
            hint("n", app::HINT_ADD, KeyCode::Char('n')),
            back,
        ];
    }
    registry_row_hint(connect)
        .into_iter()
        .chain([
            hint("/", app::HINT_SEARCH, KeyCode::Char('/')),
            hint("s", app::HINT_SYNC, KeyCode::Char('s')),
            hint("n", app::HINT_ADD, KeyCode::Char('n')),
            back,
        ])
        .collect()
}

fn registry_row_hint(connect: &ConnectScreen) -> Option<KeyHint> {
    let agents = connect.filtered_registry();
    let agent = agents.get(connect.right_selected)?;
    let label = if connect.is_configured(&agent.id) {
        app::HINT_SHOW
    } else {
        app::HINT_ADD
    };
    Some(hint("Enter", label, KeyCode::Enter))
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
