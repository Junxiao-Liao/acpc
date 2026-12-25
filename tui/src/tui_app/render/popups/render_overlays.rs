use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use rust_i18n::t;

use super::model_picker_dock::render_model_picker_dock;
use crate::strings::{app, help};
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::render::is_fullscreen_overlay;
use crate::tui_app::render_docks::render_mode_picker_dock;
use crate::tui_app::render_docks_misc::{render_bridge_dock, render_sessions_dock};
use crate::tui_app::render_form_dock::render_form_dock;
use crate::tui_app::render_research_view::render_research_view;
use crate::tui_app::render_worker_inspector::render_worker_inspector;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{accent_style, text_muted_style, text_strong_style};

use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, ScrollZone, render_screen_chrome, render_scrollbar, toast_color,
};

pub(crate) fn render_overlay(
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
            crate::tui_app::tiers_render::render_tiers_screen(frame, area, state, screen, hit_map);
        }
        Overlay::Help { scroll } => render_help_screen(frame, area, state, *scroll, hit_map),
        Overlay::ModelPicker(picker) => {
            let backdrop = picker
                .return_overlay
                .as_deref()
                .filter(|base| is_fullscreen_overlay(base));
            if let Some(base) = backdrop {
                let mut backdrop_hits = HitMap::default();
                render_overlay(frame, area, state, base, &mut backdrop_hits);
            }
            render_model_picker_dock(frame, area, state, picker, hit_map);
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
        Overlay::Bridge(ov) => {
            render_bridge_dock(
                frame,
                area,
                ov,
                state.notifications.bridge.as_ref(),
                hit_map,
            );
        }
        Overlay::Form(form) => render_form_dock(
            frame,
            area,
            form,
            state.viewport.active_scrollbar_drag == Some(ScrollZone::Form),
            hit_map,
        ),
        Overlay::WorkerInspector { worker, scroll } => {
            render_worker_inspector(frame, area, state, worker, *scroll, hit_map);
        }
        Overlay::Research(view) => render_research_view(frame, area, state, view, hit_map),
        Overlay::Tree(tree) => {
            crate::tui_app::tree_overlay::render_tree_overlay(frame, area, tree, hit_map);
        }
    }
}

pub(crate) fn help_lines() -> Vec<Line<'static>> {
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
        kv("Enter", t!(help::KEY_OPEN_RESEARCH).as_ref()),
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
        vec![Span::styled(
            format!("{} ", toast.message),
            Style::default().fg(toast_color(toast.kind)),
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
