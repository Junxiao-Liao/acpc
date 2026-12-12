use acpc_protocol::capabilities::filter_models;
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
use unicode_width::UnicodeWidthStr;

use crate::tui_app::overlay_state::{ModelPickerState, Overlay};
use crate::tui_app::render_docks::{
    render_bridge_dock, render_form_dock, render_login_dock, render_research_dock,
    render_sessions_dock, render_switch_dock,
};
use crate::tui_app::setup_render::render_setup_screen;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    ACCENT, OK_COLOR, ROW_FOCUS_BG, TEXT, TEXT_MUTED, TEXT_STRONG, TOOL_COLOR, WARN_COLOR,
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
        Overlay::Setup(setup) => render_setup_screen(frame, area, state, setup, hit_map),
        Overlay::Help { scroll } => render_help_screen(frame, area, state, *scroll, hit_map),
        Overlay::ModelPicker(picker) => {
            render_model_picker_dock(frame, area, state, picker, hit_map)
        }
        Overlay::SwitchHarness {
            harnesses,
            selected,
            scroll,
        } => render_switch_dock(frame, area, state, harnesses, *selected, *scroll, hit_map),
        Overlay::Sessions {
            sessions,
            selected,
            scroll,
        } => render_sessions_dock(frame, area, state, sessions, *selected, *scroll, hit_map),
        Overlay::Research { depth, topic } => {
            render_research_dock(frame, area, state, *depth, topic, hit_map)
        }
        Overlay::Login { harness, status } => {
            render_login_dock(frame, area, harness, status, hit_map)
        }
        Overlay::Bridge(ov) => render_bridge_dock(frame, area, ov, hit_map),
        Overlay::Form(form) => render_form_dock(frame, area, form, hit_map),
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
        ("↑↓/Wheel", "scroll", HitTarget::ActionHint("scroll")),
        ("Esc", "close", HitTarget::CloseOverlay),
    ];
    let body = render_screen_chrome(
        frame,
        area,
        &["acpc", "Help"],
        vec![Span::styled("Esc close ", Style::default().fg(TEXT_MUTED))],
        &hints,
        hit_map,
    );
    hit_map.push_scroll_zone(body, ScrollZone::OverlayList);
    let lines = vec![
        section_line("Slash Commands"),
        kv(
            "/setup  /harnesses  /config",
            "Full-screen Setup Hub (Harnesses · Tiers · Models)",
        ),
        kv(
            "/fusion  /tier",
            "Configure 1/2/3-tier Fusion topology & profiles",
        ),
        kv(
            "/model [query]",
            "Instant fuzzy model picker (set for session or harness default)",
        ),
        kv(
            "/switch [harness]",
            "Switch active harness mid-session with Semantic Handoff",
        ),
        kv(
            "/resume  /sessions",
            "Browse and resume any previous local session",
        ),
        kv(
            "/new  /clear",
            "Start a fresh session in the current workspace",
        ),
        kv(
            "/research [depth] [topic]",
            "Launch structured /research with depth selection",
        ),
        kv(
            "/login",
            "Run the configured login flow for the active harness",
        ),
        kv(
            "/workers",
            "Toggle the resizable live worker activity split pane",
        ),
        kv(
            "/bridge",
            "Connect or disconnect remote-control bridge to host-server",
        ),
        kv("/cancel", "Cancel the active turn"),
        kv("/quit  /exit", "Exit acpc cleanly"),
        Line::raw(""),
        section_line("Keyboard & Mouse"),
        kv("Enter / Shift+Enter", "Send prompt / Insert newline"),
        kv("Ctrl+O", "Open Setup Hub (Harnesses)"),
        kv("Ctrl+P", "Open Setup Hub (Tiers / Fusion)"),
        kv("Ctrl+K", "Open instant fuzzy Model Picker"),
        kv("Ctrl+R", "Open Resume Sessions dock"),
        kv(
            "Ctrl+W",
            "Toggle Workers split pane (drag divider bar to resize)",
        ),
        kv("Ctrl+S", "Toggle native Copy Mode (disables mouse capture)"),
        kv(
            "Mouse drag in transcript",
            "Select & copy clean markdown source (double-click word, triple-click line)",
        ),
        kv("Click [copy] on code", "Copy raw code block to clipboard"),
        kv(
            "Drag scrollbars / dividers",
            "Smooth scroll any pane or resize split panes",
        ),
        kv(
            "Esc",
            "Cancel pending op, clear selection, close dock/screen, or cancel turn",
        ),
        kv(
            "Ctrl+C",
            "Copy selection -> cancel op/turn -> clear input -> double-press quit",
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
        Style::default()
            .fg(ACCENT)
            .bg(ROW_FOCUS_BG)
            .add_modifier(Modifier::BOLD),
    )];
    search_spans.extend(picker.query.render_spans(
        true,
        "type to filter or enter a custom model ID...",
        false,
        search_area.width.saturating_sub(18) as usize,
        ROW_FOCUS_BG,
    ));
    let count_badge = format!(" {} total ", result.total_available);
    let used: usize = search_spans
        .iter()
        .map(|s| s.content.as_ref().width())
        .sum();
    let badge_w = count_badge.width();
    if used + badge_w < search_area.width as usize {
        search_spans.push(Span::styled(
            " ".repeat(search_area.width as usize - used - badge_w),
            Style::default().bg(ROW_FOCUS_BG),
        ));
        search_spans.push(Span::styled(
            count_badge,
            Style::default().fg(TEXT_MUTED).bg(ROW_FOCUS_BG),
        ));
    }
    frame.render_widget(Paragraph::new(Line::from(search_spans)), search_area);

    let view_h = list_area.height as usize;
    let content_w = list_area.width.saturating_sub(1) as usize;
    if result.matches.is_empty() {
        let msg = if picker.models.is_empty() {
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
            Paragraph::new(Line::from(Span::styled(
                msg,
                Style::default().fg(WARN_COLOR),
            )))
            .wrap(Wrap { trim: false }),
            list_area,
        );
    } else {
        let max_scroll = result.matches.len().saturating_sub(view_h);
        let scroll = picker.scroll.min(max_scroll);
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
                if is_current { OK_COLOR } else { TEXT },
                TEXT_MUTED,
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

    let mut foot = vec![Span::styled(
        " Enter select · ↑↓ move ",
        Style::default().fg(TEXT_MUTED),
    )];
    if picker.allow_save_default {
        let btn = button_span("Ctrl+D Save as Harness Default", false, TOOL_COLOR);
        let x = footer_area.x + 25;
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
    let probe_btn = button_span("Ctrl+T Probe", false, ACCENT);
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
        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
    ))
}

fn kv(key: &str, desc: &str) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!("  {key:<28}"), Style::default().fg(TEXT_STRONG)),
        Span::styled(desc.to_owned(), Style::default().fg(TEXT_MUTED)),
    ])
}
