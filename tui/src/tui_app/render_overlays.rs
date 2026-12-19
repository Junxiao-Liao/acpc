use acpc_protocol::capabilities::filter_models;
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
use unicode_width::UnicodeWidthStr;

use crate::tui_app::background::PendingOpKind;
use crate::tui_app::overlay_state::{ModelPickerState, Overlay};
use crate::tui_app::render_docks::{
    render_effort_picker_dock, render_mode_picker_dock, render_switch_dock, render_tier_picker_dock,
};
use crate::tui_app::render_docks_misc::{
    render_bridge_dock, render_first_run_dock, render_login_dock, render_research_dock,
    render_sessions_dock,
};
use crate::tui_app::render_form_dock::render_form_dock;
use crate::tui_app::render_worker_inspector::render_worker_inspector;
use crate::tui_app::setup_render::render_setup_screen;
use crate::tui_app::state::{ToastKind, TuiState};
use crate::tui_app::theme::{
    SPINNER, accent_color, accent_style, err_color, ok_color, row_focus_bg, text_faint_color,
    text_muted_color, text_muted_style, text_strong_style, tool_color, warn_style,
};
pub const HELP_LINE_COUNT: usize = 33;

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
        Overlay::FirstRun { selected } => render_first_run_dock(frame, area, *selected, hit_map),
        Overlay::Setup(setup) => render_setup_screen(frame, area, state, setup, hit_map),
        Overlay::Help { scroll } => render_help_screen(frame, area, state, *scroll, hit_map),
        Overlay::ModelPicker(picker) => {
            render_model_picker_dock(frame, area, state, picker, hit_map)
        }
        Overlay::ModePicker {
            modes,
            native,
            selected,
            scroll,
        } => render_mode_picker_dock(
            frame, area, state, modes, *native, *selected, *scroll, hit_map,
        ),
        Overlay::SwitchHarness {
            harnesses,
            selected,
            scroll,
        } => render_switch_dock(frame, area, state, harnesses, *selected, *scroll, hit_map),
        Overlay::Sessions {
            sessions,
            selected,
            scroll,
            query,
        } => render_sessions_dock(
            frame, area, state, sessions, *selected, *scroll, query, hit_map,
        ),
        Overlay::Research {
            depth,
            topic,
            focused,
        } => render_research_dock(frame, area, state, *depth, topic, *focused, hit_map),
        Overlay::Login { harness, status } => {
            render_login_dock(frame, area, harness, status, hit_map)
        }
        Overlay::Bridge(ov) => render_bridge_dock(frame, area, ov, hit_map),
        Overlay::Form(form) => render_form_dock(frame, area, form, hit_map),
        Overlay::WorkerInspector { worker, scroll } => {
            render_worker_inspector(frame, area, state, worker, *scroll, hit_map)
        }
        Overlay::Tree(tree) => {
            crate::tui_app::tree_overlay::render_tree_overlay(frame, area, tree, hit_map)
        }
        Overlay::TierPicker {
            command,
            rows,
            selected,
            scroll,
        } => {
            let label = match command {
                crate::tui_app::overlay_state::TierCommand::Model { .. } => {
                    "Select tier for model".to_owned()
                }
                crate::tui_app::overlay_state::TierCommand::Effort { .. } => {
                    "Select tier for effort".to_owned()
                }
            };
            render_tier_picker_dock(frame, area, rows, &label, *selected, *scroll, hit_map)
        }
        Overlay::EffortPicker {
            tier,
            harness_id,
            options,
            selected,
            scroll,
            ..
        } => render_effort_picker_dock(
            frame, area, *tier, harness_id, options, *selected, *scroll, hit_map,
        ),
    }
}

fn render_help_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    scroll: usize,
    hit_map: &mut HitMap,
) {
    let hints = [
        ("↑↓/Wheel", "scroll", None),
        ("Esc", "close", Some(HitTarget::CloseOverlay)),
    ];
    let right_spans = if let Some(toast) = &state.toast {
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
        vec![Span::styled("Esc close ", text_muted_style())]
    };
    let body = render_screen_chrome(frame, area, &["acpc", "Help"], right_spans, &hints, hit_map);
    hit_map.push_scroll_zone(body, ScrollZone::OverlayList);
    let lines = vec![
        section_line("Commands"),
        kv(
            "/setup  /harnesses",
            "Configure harnesses, tiers, and models",
        ),
        kv("/tiers  /fusion", "Configure 1/2/3-tier harnesses"),
        kv("/model [query]", "Select model (per tier in multi-tier)"),
        kv("/mode [id]", "Change approval/execution mode"),
        kv(
            "/effort [level]",
            "Select effort level (per tier in multi-tier)",
        ),
        kv("/theme [name]", "Switch terminal color theme"),
        kv("/import [session]", "Import a native harness session"),
        kv("/switch [harness]", "Switch active harness"),
        kv("/resume  /sessions", "Resume a previous session"),
        kv("/new  /clear", "Start a new session"),
        kv(
            "/copy [last|code|all]",
            "Copy message, code block, or transcript",
        ),
        kv("/tree  /rewind", "Browse turns and branches"),
        kv("/fork", "Fork conversation into a new session"),
        kv("/export [path]", "Export transcript as Markdown"),
        kv("/research [depth] [topic]", "Run structured research"),
        kv("/login", "Run harness login"),
        kv("/workers", "Toggle workers pane"),
        kv("/bridge", "Connect or disconnect remote bridge"),
        kv("/connect", "Connect the current session"),
        kv("/cancel", "Cancel active turn"),
        kv("/quit  /exit", "Exit"),
        Line::raw(""),
        section_line("Keys"),
        kv("Enter / Shift+Enter", "Send / newline"),
        kv("Shift+Tab", "Cycle approval/execution mode"),
        kv("Ctrl+O", "Toggle full detail"),
        kv("Ctrl+P", "Tiers"),
        kv("Ctrl+K", "Models / delete to line end"),
        kv("Ctrl+R", "Sessions"),
        kv("Ctrl+W / Alt+W", "Focus workers pane"),
        kv("Worker rows", "↑↓ select · Enter inspect"),
        kv("Ctrl+F", "Open pending input form"),
        kv("Ctrl+X", "Cancel active turn"),
        kv("Esc", "Cancel op / close overlay / cancel turn"),
        kv(
            "Ctrl+C",
            "Copy selection / cancel / clear / double-press quit",
        ),
    ];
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
        state.active_scrollbar_drag == Some(ScrollZone::OverlayList),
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
    let spin = SPINNER[(state.tick as usize) % SPINNER.len()];
    let loading_label = match state.pending_op_kind() {
        Some(PendingOpKind::LoadingModels) if picker.loading => {
            Some(format!("{spin} Loading models..."))
        }
        Some(PendingOpKind::ProbingHarness(label)) => Some(format!("{spin} Probing '{label}'...")),
        _ if picker.loading => Some(format!("{spin} Loading models...")),
        _ => None,
    };
    let desired = (result.matches.len().clamp(3, 12) + 6) as u16;
    let inner = render_dock_chrome(frame, area, desired, &picker.title, "Esc close", hit_map);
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
        " Search: ",
        accent_style()
            .bg(row_focus_bg())
            .add_modifier(Modifier::BOLD),
    )];
    search_spans.extend(picker.query.render_spans(
        true,
        "type to filter or enter a custom model ID...",
        false,
        search_area.width.saturating_sub(18) as usize,
        row_focus_bg(),
    ));
    let count_badge = if result.matches.len() < result.total_available {
        format!(
            " showing {} of {} ",
            result.matches.len(),
            result.total_available
        )
    } else {
        format!(" {} total ", result.total_available)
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
            " Loading effort options..."
        } else {
            " Effort not supported"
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
            Span::styled(" Effort (ACP thought_level): ", text_muted_style()),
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
                    "  ←/→ adjust · saved with model"
                } else {
                    "  ←/→ adjust"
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
                "  No models cached/advertised yet. Type a model ID and press Enter, or press Ctrl+T to probe."
                    .to_owned()
            } else {
                format!(
                    "  Press Enter to use custom model ID '{}'.",
                    picker.query.value().trim()
                )
            }
        } else {
            format!(
                "  No match for '{}'. Press Enter to use it as a custom model ID.",
                picker.query.value().trim()
            )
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
            state.active_scrollbar_drag == Some(ScrollZone::OverlayList),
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
            " Enter save model + effort · ↑↓ move "
        } else {
            " Enter select · ↑↓ move "
        };
        foot.push(Span::styled(select_hint, text_muted_style()));
    }
    if picker.allow_save_default {
        let btn = button_span("Ctrl+D Save as Harness Default", false, tool_color());
        let inline_w: usize = foot.iter().map(|span| span.content.as_ref().width()).sum();
        let x = footer_area.x + inline_w as u16 + 1;
        let w = btn.content.as_ref().width() as u16;
        if x + w <= footer_area.x + footer_area.width {
            hit_map.push_target(
                Rect::new(x, footer_area.y, w, 1),
                HitTarget::PickerAction("save_default"),
            );
            foot.push(Span::raw(" "));
            foot.push(btn);
        }
    }
    let probing = matches!(
        state.pending_op_kind(),
        Some(PendingOpKind::ProbingHarness(_))
    );
    let probe_label = if probing {
        format!("{spin} Probing...")
    } else {
        "Ctrl+T Probe".to_owned()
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
