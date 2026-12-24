use acpc_protocol::capabilities::filter_models;
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
use unicode_width::UnicodeWidthStr;

use rust_i18n::t;

use crate::strings::{app, help, tiers};
use crate::tui_app::background::PendingOpKind;
use crate::tui_app::overlay_state::{ModelPickerState, Overlay};
use crate::tui_app::render_docks::render_mode_picker_dock;
use crate::tui_app::render_docks_misc::{render_bridge_dock, render_sessions_dock};
use crate::tui_app::render_form_dock::render_form_dock;
use crate::tui_app::render_worker_inspector::render_worker_inspector;
use crate::tui_app::state::{ToastKind, TuiState};
use crate::tui_app::theme::{
    SPINNER, accent_color, accent_style, err_color, ok_color, row_focus_bg, text_faint_color,
    text_muted_color, text_muted_style, text_strong_style, tool_color, warn_style,
};

use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, ScrollZone, button_span, full_row, render_dock_chrome, render_screen_chrome,
    render_scrollbar,
};

pub fn render_overlay(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    overlay: &Overlay,
    hit_map: &mut HitMap,
) {
    match overlay {
        Overlay::Connect(connect) => crate::tui_app::connect_render::render_connect_screen(
            frame, area, state, connect, hit_map,
        ),
        Overlay::Tiers(screen) => {
            crate::tui_app::tiers_render::render_tiers_screen(frame, area, state, screen, hit_map)
        }
        Overlay::Help { scroll } => render_help_screen(frame, area, state, *scroll, hit_map),
        Overlay::ModelPicker(picker) => {
            let backdrop = picker.return_overlay.as_deref().filter(|base| {
                matches!(
                    base,
                    Overlay::Tiers(_)
                        | Overlay::Connect(_)
                        | Overlay::Help { .. }
                        | Overlay::WorkerInspector { .. }
                )
            });
            if let Some(base) = backdrop {
                let mut backdrop_hits = HitMap::default();
                render_overlay(frame, area, state, base, &mut backdrop_hits);
            }
            render_model_picker_dock(frame, area, state, picker, hit_map)
        }
        Overlay::ModePicker {
            modes,
            native,
            selected,
            scroll,
        } => render_mode_picker_dock(
            frame,
            area,
            state,
            modes,
            crate::tui_app::render_docks::ModePickerView {
                native: *native,
                selected: *selected,
                scroll: *scroll,
            },
            hit_map,
        ),
        Overlay::Sessions {
            sessions,
            selected,
            scroll,
            query,
        } => render_sessions_dock(
            frame,
            area,
            state,
            sessions,
            crate::tui_app::render_docks_misc::SessionsDockView {
                selected: *selected,
                scroll: *scroll,
                query,
            },
            hit_map,
        ),
        Overlay::Bridge(ov) => render_bridge_dock(frame, area, ov, hit_map),
        Overlay::Form(form) => render_form_dock(
            frame,
            area,
            form,
            state.viewport.active_scrollbar_drag == Some(ScrollZone::Form),
            hit_map,
        ),
        Overlay::WorkerInspector { worker, scroll } => {
            render_worker_inspector(frame, area, state, worker, *scroll, hit_map)
        }
        Overlay::Tree(tree) => {
            crate::tui_app::tree_overlay::render_tree_overlay(frame, area, tree, hit_map)
        }
    }
}

pub fn help_lines() -> Vec<Line<'static>> {
    let keys: Vec<String> = crate::tui_app::commands::SLASH_COMMANDS
        .iter()
        .map(|cmd| {
            if cmd.aliases.is_empty() {
                cmd.name.to_owned()
            } else {
                format!("{} ({})", cmd.name, cmd.aliases.join(", "))
            }
        })
        .collect();
    let width = keys.iter().map(|key| key.len()).max().unwrap_or(0) + 2;
    let mut lines = vec![section_line(t!(help::SECTION_COMMANDS).as_ref())];
    for (cmd, key) in crate::tui_app::commands::SLASH_COMMANDS.iter().zip(keys) {
        lines.push(Line::from(vec![
            Span::styled(format!("  {key:<width$}"), text_strong_style()),
            Span::styled(t!(cmd.description_key), text_muted_style()),
        ]));
    }
    lines.extend([
        Line::raw(""),
        section_line(t!(help::SECTION_KEYS).as_ref()),
        kv("Shift+Tab", t!(help::KEY_CYCLE_APPROVAL).as_ref()),
        kv("Ctrl+O", t!(help::KEY_TOGGLE_TRANSCRIPT).as_ref()),
        kv("Esc", t!(help::KEY_CANCEL_CLOSE).as_ref()),
        kv("Ctrl+C", t!(help::KEY_CTRL_C).as_ref()),
        kv("PageUp / PageDown", t!(help::KEY_SCROLL).as_ref()),
        kv("Alt+W", t!(help::KEY_FOCUS_WORKERS).as_ref()),
    ]);
    lines
}

fn render_help_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    scroll: usize,
    hit_map: &mut HitMap,
) {
    let hints = [
        ("↑↓/Wheel", t!(app::HINT_SCROLL), None),
        ("Esc", t!(app::HINT_CLOSE), Some(HitTarget::CloseOverlay)),
    ];
    let right_spans = if let Some(toast) = &state.notifications.toast {
        let color = match toast.kind {
            ToastKind::Info => tool_color(),
            ToastKind::Success => ok_color(),
            ToastKind::Error => err_color(),
        };
        vec![Span::styled(
            format!("{} ", toast.message),
            Style::default().fg(color),
        )]
    } else {
        vec![Span::styled(t!(help::ESC_CLOSE), text_muted_style())]
    };
    let crumb = t!(help::BREADCRUMB);
    let body = render_screen_chrome(
        frame,
        area,
        &["acpc", crumb.as_ref()],
        right_spans,
        &hints,
        hit_map,
    );
    hit_map.push_scroll_zone(body, ScrollZone::OverlayList);
    let lines = help_lines();
    let total = lines.len();
    let view_h = body.height as usize;
    let max_scroll = total.saturating_sub(view_h);
    let clamped = scroll.min(max_scroll);
    let visible: Vec<Line<'static>> = lines.into_iter().skip(clamped).take(view_h).collect();
    frame.render_widget(
        Paragraph::new(visible),
        Rect::new(body.x, body.y, body.width.saturating_sub(1), body.height),
    );
    if let Some(sb) = render_scrollbar(
        frame,
        body,
        total,
        view_h,
        clamped,
        state.viewport.active_scrollbar_drag == Some(ScrollZone::OverlayList),
    ) {
        hit_map.push_scrollbar(ScrollZone::OverlayList, sb);
    }
}

fn render_model_picker_dock(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    picker: &ModelPickerState,
    hit_map: &mut HitMap,
) {
    let result = filter_models(
        &picker.models,
        picker.current_model.as_deref(),
        picker.query.value(),
    );
    let spin = SPINNER[(state.viewport.tick as usize) % SPINNER.len()];
    let loading_label = match state.pending_op_kind() {
        Some(PendingOpKind::ProbingHarness(label)) => {
            Some(t!(tiers::PROBING_HARNESS, id = label).into_owned())
        }
        _ if picker.loading => Some(t!(tiers::PICKER_LOADING_MODELS, spin = spin).into_owned()),
        _ => None,
    };
    let desired = (result.matches.len().clamp(3, 12) + 6) as u16;
    let inner = render_dock_chrome(
        frame,
        area,
        desired,
        &picker.title,
        t!(tiers::PICKER_ESC_CLOSE).as_ref(),
        hit_map,
    );
    if inner.height < 4 || inner.width < 16 {
        return;
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(2),
            Constraint::Length(1),
        ])
        .split(inner);

    let search_area = chunks[0];
    let list_area = chunks[2];
    let footer_area = chunks[3];
    hit_map.push_target(search_area, HitTarget::PickerSearchInput);
    hit_map.push_scroll_zone(list_area, ScrollZone::OverlayList);

    let mut search_spans = vec![Span::styled(
        t!(tiers::PICKER_SEARCH_LABEL),
        accent_style()
            .bg(row_focus_bg())
            .add_modifier(Modifier::BOLD),
    )];
    search_spans.extend(picker.query.render_spans(
        true,
        t!(tiers::PICKER_SEARCH_PLACEHOLDER).as_ref(),
        false,
        search_area.width.saturating_sub(18) as usize,
        row_focus_bg(),
    ));
    let count_badge = if result.matches.len() < result.total_available {
        t!(
            tiers::PICKER_SHOWING,
            shown = result.matches.len(),
            total = result.total_available
        )
        .into_owned()
    } else {
        t!(tiers::PICKER_TOTAL, total = result.total_available).into_owned()
    };
    let used: usize = search_spans
        .iter()
        .map(|s| s.content.as_ref().width())
        .sum();
    let badge_w = count_badge.width();
    if used + badge_w < search_area.width as usize {
        search_spans.push(Span::styled(
            " ".repeat(search_area.width as usize - used - badge_w),
            Style::default().bg(row_focus_bg()),
        ));
        search_spans.push(Span::styled(
            count_badge,
            text_muted_style().bg(row_focus_bg()),
        ));
    }
    frame.render_widget(Paragraph::new(Line::from(search_spans)), search_area);
    let cursor_x = search_area.x.saturating_add(
        9 + picker
            .query
            .cursor_visual_col(search_area.width.saturating_sub(18) as usize) as u16,
    );
    if cursor_x < search_area.x.saturating_add(search_area.width) {
        frame.set_cursor_position((cursor_x, search_area.y));
    }

    let effort_area = chunks[1];
    if picker.effort_options.is_empty() {
        let message = if picker.loading {
            t!(tiers::PICKER_LOADING_EFFORT)
        } else {
            t!(tiers::PICKER_EFFORT_NOT_SUPPORTED)
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                message,
                Style::default().fg(text_faint_color()),
            ))),
            effort_area,
        );
    } else {
        hit_map.push_target(effort_area, HitTarget::PickerAction("effort"));
        let selected = picker
            .effort_options
            .get(picker.effort_selected.min(picker.effort_options.len() - 1));
        let effort_spans = vec![
            Span::styled(t!(tiers::PICKER_EFFORT_LABEL), text_muted_style()),
            Span::styled("● ", accent_style().add_modifier(Modifier::BOLD)),
            Span::styled(
                selected
                    .map(|choice| choice.name.clone())
                    .unwrap_or_default(),
                accent_style().add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                if matches!(
                    picker.target,
                    crate::tui_app::overlay_state::ModelPickerTarget::HarnessDefault { .. }
                ) {
                    t!(tiers::PICKER_EFFORT_HINT_SAVE)
                } else {
                    t!(tiers::PICKER_EFFORT_HINT)
                },
                Style::default().fg(text_faint_color()),
            ),
        ];
        frame.render_widget(Paragraph::new(Line::from(effort_spans)), effort_area);
    }

    let view_h = list_area.height as usize;
    let content_w = list_area.width.saturating_sub(1) as usize;
    if result.matches.is_empty() {
        let msg = if let Some(label) = loading_label.as_ref() {
            format!("  {label}")
        } else if picker.models.is_empty() {
            if picker.query.is_empty() {
                t!(tiers::PICKER_NO_MODELS).into_owned()
            } else {
                t!(tiers::PICKER_USE_CUSTOM, id = picker.query.value().trim()).into_owned()
            }
        } else {
            t!(tiers::PICKER_NO_MATCH, query = picker.query.value().trim()).into_owned()
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(msg, warn_style()))).wrap(Wrap { trim: false }),
            list_area,
        );
    } else {
        let max_scroll = result.matches.len().saturating_sub(view_h);
        let mut scroll = picker.scroll.min(max_scroll);
        if picker.selected < scroll {
            scroll = picker.selected;
        } else if view_h > 0 && picker.selected >= scroll + view_h {
            scroll = (picker.selected + 1).saturating_sub(view_h).min(max_scroll);
        }
        let mut lines = Vec::with_capacity(view_h);
        for (offset, model) in result.matches.iter().skip(scroll).take(view_h).enumerate() {
            let abs_idx = scroll + offset;
            let is_sel = abs_idx == picker.selected;
            let is_current = picker.current_model.as_deref() == Some(model.id.as_str());
            let left = if is_current {
                format!("★ {}", model.name)
            } else {
                model.name.clone()
            };
            let right = match &model.description {
                Some(desc) if !desc.is_empty() => format!("{} · {desc}", model.id),
                _ => model.id.clone(),
            };
            lines.push(full_row(
                is_sel,
                content_w,
                &left,
                &right,
                if is_current {
                    ok_color()
                } else {
                    text_muted_color()
                },
                text_muted_color(),
            ));
            hit_map.push_target(
                Rect::new(
                    list_area.x,
                    list_area.y + offset as u16,
                    list_area.width.saturating_sub(1),
                    1,
                ),
                HitTarget::PickerRow(abs_idx),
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
            result.matches.len(),
            view_h,
            scroll,
            state.viewport.active_scrollbar_drag == Some(ScrollZone::OverlayList),
        ) {
            hit_map.push_scrollbar(ScrollZone::OverlayList, sb);
        }
    }

    let mut foot = Vec::new();
    if let Some(label) = loading_label {
        foot.push(Span::styled(
            format!(" {label} "),
            accent_style().add_modifier(Modifier::BOLD),
        ));
    } else {
        let select_hint = if matches!(
            picker.target,
            crate::tui_app::overlay_state::ModelPickerTarget::HarnessDefault { .. }
        ) {
            t!(tiers::PICKER_FOOTER_SAVE)
        } else {
            t!(tiers::PICKER_FOOTER_SELECT)
        };
        foot.push(Span::styled(select_hint, text_muted_style()));
    }
    let probing = matches!(
        state.pending_op_kind(),
        Some(PendingOpKind::ProbingHarness(_))
    );
    let probe_label = if probing {
        t!(app::PROBING, spin = spin).into_owned()
    } else {
        t!(app::PROBE).into_owned()
    };
    let probe_btn = button_span(&probe_label, false, accent_color());
    let pw = probe_btn.content.as_ref().width() as u16;
    let px = footer_area.x + footer_area.width.saturating_sub(pw + 1);
    let used: usize = foot.iter().map(|s| s.content.as_ref().width()).sum();
    if footer_area.x as usize + used + 2 < px as usize {
        foot.push(Span::raw(
            " ".repeat(px as usize - footer_area.x as usize - used),
        ));
        foot.push(probe_btn);
        hit_map.push_target(
            Rect::new(px, footer_area.y, pw, 1),
            HitTarget::PickerAction("probe"),
        );
    }
    frame.render_widget(Paragraph::new(Line::from(foot)), footer_area);
}

fn section_line(title: &str) -> Line<'static> {
    Line::from(Span::styled(
        format!("  {title}"),
        accent_style().add_modifier(Modifier::BOLD),
    ))
}

fn kv(key: &str, desc: &str) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!("  {key:<28}"), text_strong_style()),
        Span::styled(desc.to_owned(), text_muted_style()),
    ])
}
