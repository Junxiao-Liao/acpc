use std::borrow::Cow;

use acpc_core::RegistryResolution;
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
use rust_i18n::t;

use crate::strings::{app, connect};
use crate::tui_app::background::PendingOpKind;
use crate::tui_app::connect_form_render::{
    render_connect_login_view, render_consent_view, render_harness_form_view,
};
use crate::tui_app::connect_state::{ConnectPane, ConnectScreen};
use crate::tui_app::overlay_state::format_cmd_line;
use crate::tui_app::state::{ToastKind, TuiState};
use crate::tui_app::theme::{
    SPINNER, accent_color, accent_style, err_color, ok_color, row_focus_bg, surface_bg, text_color,
    text_faint_color, text_muted_color, text_muted_style, tool_color, warn_color,
};
use crate::tui_app::ui_chrome::{
    DividerId, DividerMetrics, HitMap, HitTarget, ScrollZone, full_row, render_divider,
    render_screen_chrome, render_scrollbar,
};

pub fn render_connect_screen(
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
    let mut right_spans = Vec::new();
    if connect.loading {
        let spin = SPINNER[(state.viewport.tick as usize) % SPINNER.len()];
        right_spans.push(Span::styled(
            t!(connect::LOADING_CLIENTS, spin = spin),
            accent_style().add_modifier(Modifier::BOLD),
        ));
    } else if let Some(toast) = state
        .notifications.toast
        .as_ref()
        .filter(|toast| toast.message != connect.status)
    {
        let color = match toast.kind {
            ToastKind::Info => tool_color(),
            ToastKind::Success => ok_color(),
            ToastKind::Error => err_color(),
        };
        right_spans.push(Span::styled(
            format!("{} ", toast.message),
            Style::default().fg(color),
        ));
    } else if !connect.configured.is_empty() {
        right_spans.push(Span::styled(
            t!(connect::CLIENT_COUNT, count = connect.configured.len()),
            text_muted_style(),
        ));
    }

    let hints = build_connect_hints(connect);
    let body = render_screen_chrome(frame, area, breadcrumbs, right_spans, &hints, hit_map);
    if body.height < 4 || body.width < 20 {
        return;
    }

    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(3),
            Constraint::Length(u16::from(!connect.status.is_empty())),
        ])
        .split(body);

    if let Some(consent) = &connect.pending_consent {
        render_consent_view(frame, sections[0], consent, hit_map);
    } else if let Some((harness, status)) = &connect.login {
        render_connect_login_view(frame, sections[0], harness, status, hit_map);
    } else if let Some(form) = &connect.form {
        render_harness_form_view(frame, sections[0], state, form, hit_map);
    } else {
        render_connect_panes(frame, sections[0], state, connect, hit_map);
    }

    if !connect.status.is_empty() && sections[1].height > 0 {
        let color = if connect.status_is_error {
            err_color()
        } else {
            ok_color()
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                format!("  {}", connect.status),
                Style::default().fg(color),
            ))),
            sections[1],
        );
    }
}

fn build_connect_hints(
    connect: &ConnectScreen,
) -> Vec<(&'static str, Cow<'static, str>, Option<HitTarget>)> {
    if connect.pending_consent.is_some() {
        return vec![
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
        ];
    }
    if connect.login.is_some() {
        return vec![("Esc", t!(app::HINT_CLOSE), Some(HitTarget::CloseOverlay))];
    }
    if connect.form.is_some() {
        return vec![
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
        ];
    }
    if connect.filtering {
        return vec![
            ("Enter", t!(app::HINT_APPLY_FILTER), None),
            ("Esc", t!(app::HINT_CANCEL), Some(HitTarget::CloseOverlay)),
        ];
    }
    match connect.active_pane {
        ConnectPane::Configured => vec![
            ("Enter", t!(app::HINT_ACTIVATE), None),
            ("e", t!(app::HINT_EDIT), None),
            ("l", t!(app::HINT_LOGIN), None),
            ("p", t!(app::HINT_PROBE), None),
            ("Del", t!(app::HINT_DELETE), None),
            ("←→", t!(app::HINT_PANE), None),
            ("Esc", t!(app::HINT_CLOSE), Some(HitTarget::CloseOverlay)),
        ],
        ConnectPane::Registry => vec![
            ("Enter", t!(app::HINT_ADD_CLIENT), None),
            ("/", t!(app::HINT_FILTER), None),
            ("←→", t!(app::HINT_PANE), None),
            ("Esc", t!(app::HINT_CLOSE), Some(HitTarget::CloseOverlay)),
        ],
    }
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

fn render_pane_header(frame: &mut Frame<'_>, area: Rect, title: &str, focused: bool) {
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

fn render_configured_pane(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    connect: &ConnectScreen,
    hit_map: &mut HitMap,
) {
    let focused = connect.active_pane == ConnectPane::Configured;
    hit_map.push_scroll_zone(area, ScrollZone::ConnectLeft);
    render_pane_header(
        frame,
        Rect::new(area.x, area.y, area.width, 1),
        t!(connect::PANE_CONFIGURED).as_ref(),
        focused,
    );
    let inner = Rect::new(
        area.x,
        area.y + 1,
        area.width,
        area.height.saturating_sub(1),
    );
    if inner.height == 0 || inner.width < 8 {
        return;
    }
    hit_map.push_scroll_zone(inner, ScrollZone::ConnectLeft);

    let content_w = inner.width.saturating_sub(1) as usize;
    let mut rows: Vec<(Line<'static>, HitTarget)> = Vec::new();

    let add_sel = focused && connect.left_selected == 0;
    rows.push((
        full_row(
            add_sel,
            content_w,
            t!(connect::ADD_CUSTOM).as_ref(),
            "",
            tool_color(),
            text_faint_color(),
        ),
        HitTarget::ConnectAddCustom,
    ));

    let sync_sel = focused && connect.left_selected == 1;
    let sync_label = if matches!(
        state.pending_op_kind(),
        Some(PendingOpKind::SyncingRegistry)
    ) {
        let spin = SPINNER[(state.viewport.tick as usize) % SPINNER.len()];
        t!(connect::SYNCING_REGISTRY, spin = spin).into_owned()
    } else if connect.registry_synced_at_ms.is_some() {
        t!(connect::REFRESH_REGISTRY).into_owned()
    } else {
        t!(connect::SYNC_REGISTRY).into_owned()
    };
    rows.push((
        full_row(
            sync_sel,
            content_w,
            &sync_label,
            "",
            accent_color(),
            text_faint_color(),
        ),
        HitTarget::ConnectSyncRegistry,
    ));

    if connect.configured.is_empty() {
        rows.push((
            Line::from(Span::styled(
                t!(connect::NO_CLIENTS),
                Style::default().fg(text_faint_color()),
            )),
            HitTarget::ConnectAddCustom,
        ));
    } else {
        for (idx, (id, harness)) in connect.configured.iter().enumerate() {
            let sel = focused && connect.left_selected == idx + 2;
            let is_active = state.session.harness == *id;
            let model_tag = harness
                .default_model()
                .map(|m| t!(connect::MODEL_TAG, model = m).into_owned())
                .unwrap_or_else(|| t!(connect::MODEL_TAG_DEFAULT).into_owned());
            let cached_count = connect.harness_models.get(id).map(Vec::len).unwrap_or(0);
            let left = if is_active {
                format!("● {id}")
            } else {
                format!("  {id}")
            };
            let cmd = format_cmd_line(&harness.command, &harness.args);
            let probing = matches!(
                state.pending_op_kind(),
                Some(PendingOpKind::ProbingHarness(probing_id)) if probing_id == id
            );
            let mut right = if cached_count > 0 {
                format!("{model_tag} ({cached_count}) · {cmd}")
            } else {
                format!("{model_tag} · {cmd}")
            };
            if probing {
                let spin = SPINNER[(state.viewport.tick as usize) % SPINNER.len()];
                right = t!(connect::PROBING_INLINE, spin = spin, right = right).into_owned();
            }
            rows.push((
                full_row(
                    sel,
                    content_w,
                    &left,
                    &right,
                    if is_active { ok_color() } else { text_color() },
                    text_muted_color(),
                ),
                HitTarget::ConnectConfiguredRow(idx),
            ));
        }
    }

    let view_h = inner.height as usize;
    let max_scroll = rows.len().saturating_sub(view_h);
    let mut scroll = connect.left_scroll.min(max_scroll);
    if focused {
        if connect.left_selected < scroll {
            scroll = connect.left_selected;
        } else if view_h > 0 && connect.left_selected >= scroll + view_h {
            scroll = (connect.left_selected + 1)
                .saturating_sub(view_h)
                .min(max_scroll);
        }
    }
    let visible_lines: Vec<Line<'static>> = rows
        .iter()
        .skip(scroll)
        .take(view_h)
        .enumerate()
        .map(|(offset, (line, target))| {
            hit_map.push_target(
                Rect::new(
                    inner.x,
                    inner.y + offset as u16,
                    inner.width.saturating_sub(1),
                    1,
                ),
                target.clone(),
            );
            line.clone()
        })
        .collect();
    frame.render_widget(
        Paragraph::new(visible_lines),
        Rect::new(
            inner.x,
            inner.y,
            inner.width.saturating_sub(1),
            inner.height,
        ),
    );
    if let Some(sb) = render_scrollbar(
        frame,
        inner,
        rows.len(),
        view_h,
        scroll,
        state.viewport.active_scrollbar_drag == Some(ScrollZone::ConnectLeft),
    ) {
        hit_map.push_scrollbar(ScrollZone::ConnectLeft, sb);
    }
}

fn render_registry_pane(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    connect: &ConnectScreen,
    hit_map: &mut HitMap,
) {
    let focused = connect.active_pane == ConnectPane::Registry;
    hit_map.push_scroll_zone(area, ScrollZone::ConnectRight);
    let title = match connect.registry_synced_at_ms {
        Some(_) => t!(
            connect::PANE_REGISTRY_COUNT,
            count = connect.registry_agents.len()
        )
        .into_owned(),
        None => t!(connect::PANE_REGISTRY).into_owned(),
    };
    render_pane_header(
        frame,
        Rect::new(area.x, area.y, area.width, 1),
        &title,
        focused,
    );
    let inner = Rect::new(
        area.x,
        area.y + 1,
        area.width,
        area.height.saturating_sub(1),
    );
    if inner.height < 2 || inner.width < 8 {
        return;
    }

    let filter_area = Rect::new(inner.x, inner.y, inner.width, 1);
    let list_area = Rect::new(
        inner.x,
        inner.y + 1,
        inner.width,
        inner.height.saturating_sub(1),
    );
    hit_map.push_target(filter_area, HitTarget::ConnectFilterInput);
    hit_map.push_scroll_zone(list_area, ScrollZone::ConnectRight);

    let filter_bg = if connect.filtering {
        row_focus_bg()
    } else {
        surface_bg()
    };
    let mut filter_spans = vec![Span::styled(
        t!(connect::FILTER_LABEL),
        Style::default()
            .fg(if connect.filtering {
                accent_color()
            } else {
                text_muted_color()
            })
            .bg(filter_bg)
            .add_modifier(Modifier::BOLD),
    )];
    filter_spans.extend(connect.filter.render_spans(
        connect.filtering,
        t!(connect::FILTER_PLACEHOLDER).as_ref(),
        false,
        inner.width.saturating_sub(13) as usize,
        filter_bg,
    ));
    frame.render_widget(Paragraph::new(Line::from(filter_spans)), filter_area);
    if connect.filtering {
        let cursor_x = filter_area.x.saturating_add(
            13 + connect
                .filter
                .cursor_visual_col(filter_area.width.saturating_sub(13) as usize)
                as u16,
        );
        if cursor_x < filter_area.x.saturating_add(filter_area.width) {
            frame.set_cursor_position((cursor_x, filter_area.y));
        }
    }

    let reg_list = connect.filtered_registry();
    if reg_list.is_empty() {
        let msg = if matches!(
            state.pending_op_kind(),
            Some(PendingOpKind::SyncingRegistry)
        ) {
            let spin = SPINNER[(state.viewport.tick as usize) % SPINNER.len()];
            t!(connect::SYNCING_REGISTRY_INDENTED, spin = spin).into_owned()
        } else if connect.registry_synced_at_ms.is_none() {
            t!(connect::REGISTRY_NOT_SYNCED).into_owned()
        } else if connect.filter.is_empty() {
            t!(connect::REGISTRY_ALL_CONFIGURED).into_owned()
        } else {
            t!(connect::REGISTRY_NO_MATCH, query = connect.filter.value()).into_owned()
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                msg,
                Style::default().fg(text_faint_color()),
            )))
            .wrap(Wrap { trim: false }),
            list_area,
        );
        return;
    }

    let view_h = list_area.height as usize;
    let content_w = list_area.width.saturating_sub(1) as usize;
    let max_scroll = reg_list.len().saturating_sub(view_h);
    let mut scroll = connect.right_scroll.min(max_scroll);
    if focused && !connect.filtering {
        if connect.right_selected < scroll {
            scroll = connect.right_selected;
        } else if view_h > 0 && connect.right_selected >= scroll + view_h {
            scroll = (connect.right_selected + 1)
                .saturating_sub(view_h)
                .min(max_scroll);
        }
    }
    let mut lines = Vec::with_capacity(view_h);
    for (offset, agent) in reg_list.iter().skip(scroll).take(view_h).enumerate() {
        let abs_idx = scroll + offset;
        let selected = focused && !connect.filtering && abs_idx == connect.right_selected;
        let (badge, detail, color) = match &agent.resolution {
            RegistryResolution::LocalBinary { command, args } => (
                t!(connect::BADGE_PATH),
                format_cmd_line(command, args),
                ok_color(),
            ),
            RegistryResolution::PackageRunner {
                runner,
                runner_available,
                command,
                args,
                ..
            } => {
                let tag = match (runner.as_str(), *runner_available) {
                    ("uvx", true) => t!(connect::BADGE_UVX),
                    ("uvx", false) => t!(connect::BADGE_UVX_MISSING),
                    (_, true) => t!(connect::BADGE_NPX),
                    (_, false) => t!(connect::BADGE_NPX_MISSING),
                };
                (tag, format_cmd_line(command, args), warn_color())
            }
            RegistryResolution::Unavailable {
                expected_binary, ..
            } => {
                let info = expected_binary
                    .as_deref()
                    .map(|bin| t!(connect::INSTALL_BINARY, bin = bin).into_owned())
                    .or_else(|| agent.website.clone())
                    .unwrap_or_else(|| t!(connect::MANUAL_SETUP).into_owned());
                (t!(connect::BADGE_MANUAL), info, text_faint_color())
            }
        };
        lines.push(full_row(
            selected,
            content_w,
            &format!("+ {} {badge}", agent.id),
            &format!("{} · {detail}", agent.name),
            color,
            text_muted_color(),
        ));
        hit_map.push_target(
            Rect::new(
                list_area.x,
                list_area.y + offset as u16,
                list_area.width.saturating_sub(1),
                1,
            ),
            HitTarget::ConnectRegistryRow(abs_idx),
        );
    }
    frame.render_widget(
        Paragraph::new(lines),
        Rect::new(
            list_area.x,
            list_area.y,
            list_area.width.saturating_sub(1),
            list_area.height,
        ),
    );
    if let Some(sb) = render_scrollbar(
        frame,
        list_area,
        reg_list.len(),
        view_h,
        scroll,
        state.viewport.active_scrollbar_drag == Some(ScrollZone::ConnectRight),
    ) {
        hit_map.push_scrollbar(ScrollZone::ConnectRight, sb);
    }
}
