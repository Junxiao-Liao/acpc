use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use super::mode_picker_dock::{mode_list, render_mode_picker_dock};
use super::model_picker_dock::render_model_picker_dock;
use crate::strings::{app, connect, help, tiers};
use crate::tui_app::bridge_dock::render_bridge_dock;
use crate::tui_app::commands::SLASH_COMMANDS;
use crate::tui_app::conversation_tree::render_tree_screen;
use crate::tui_app::markdown::wrap_words;
use crate::tui_app::overlay_state::{Overlay, SetupTab};
use crate::tui_app::render::is_fullscreen_overlay;
use crate::tui_app::render_docks_misc::render_sessions_dock;
use crate::tui_app::render_research_view::render_research_view;
use crate::tui_app::side_question::render_side_question;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{accent_style, text_muted_style, text_strong_style};

use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, ScrollZone, render_screen_chrome, render_scrollbar,
    render_tabbed_screen_chrome,
};

pub(crate) fn render_setup_tab_chrome<L: AsRef<str>>(
    frame: &mut Frame<'_>,
    area: Rect,
    active_tab: SetupTab,
    right_spans: Vec<Span<'static>>,
    key_hints: &[(&str, L, Option<HitTarget>)],
    hit_map: &mut HitMap,
) -> Rect {
    let tabs = [
        (
            SetupTab::Harnesses,
            t!(connect::TAB_HARNESSES),
            HitTarget::SetupTab(SetupTab::Harnesses),
        ),
        (
            SetupTab::Tiers,
            t!(tiers::BREADCRUMB),
            HitTarget::SetupTab(SetupTab::Tiers),
        ),
    ];
    render_tabbed_screen_chrome(
        frame,
        area,
        &tabs,
        &active_tab,
        right_spans,
        key_hints,
        hit_map,
    )
}

pub(crate) fn render_overlay(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    overlay: &Overlay,
    hit_map: &mut HitMap,
) {
    match overlay {
        Overlay::Setup(setup) => match setup.active_tab {
            SetupTab::Harnesses => crate::tui_app::connect_render::render_connect_screen(
                frame,
                area,
                state,
                &setup.connect,
                hit_map,
            ),
            SetupTab::Tiers => crate::tui_app::tiers_render::render_tiers_screen(
                frame,
                area,
                state,
                &setup.tiers,
                hit_map,
            ),
        },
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
            selected,
            scroll,
        } => render_mode_picker_dock(
            frame,
            area,
            &mode_list(state, modes, *selected, *scroll),
            hit_map,
        ),
        Overlay::Sessions {
            sessions,
            selected,
            scroll,
            query,
            pending_delete,
        } => render_sessions_dock(
            frame,
            area,
            state,
            sessions,
            crate::tui_app::render_docks_misc::SessionsDockView {
                selected: *selected,
                scroll: *scroll,
                query,
                pending_delete: pending_delete.as_ref(),
            },
            hit_map,
        ),
        Overlay::Bridge(ov) => {
            render_bridge_dock(frame, area, ov, state.session.logical_session_id, hit_map);
        }
        Overlay::Form(_) | Overlay::WorkerInspector { .. } => {}
        Overlay::SideQuestion(view) => render_side_question(frame, area, state, view, hit_map),
        Overlay::Research(view) => render_research_view(frame, area, state, view, hit_map),
        Overlay::Tree(view) => render_tree_screen(frame, area, state, view, hit_map),
    }
}

fn help_lines(width: usize) -> Vec<Line<'static>> {
    let commands = SLASH_COMMANDS.iter().map(|command| {
        let description = t!(command.description_key);
        let meaning = if command.aliases.is_empty() {
            description.into_owned()
        } else {
            format!("{description} ({})", command.aliases.join(", "))
        };
        (command.name, meaning)
    });
    let shortcuts = [
        ("/", help::KEY_COMMANDS),
        ("@", help::KEY_FILES),
        ("Alt+Enter", help::KEY_NEWLINE),
        ("↑ ↓", help::KEY_HISTORY),
        ("Shift+Tab", help::KEY_CYCLE_APPROVAL),
        ("Ctrl+F", help::KEY_QUESTIONS),
        ("Ctrl+O", help::KEY_TOGGLE_TRANSCRIPT),
        ("PgUp PgDn", help::KEY_SCROLL),
        ("Enter", help::KEY_OPEN_RESEARCH),
        ("Alt+T", help::KEY_FOCUS_TRANSCRIPT),
        ("Alt+W", help::KEY_FOCUS_WORKERS),
        ("Esc", help::KEY_CANCEL_CLOSE),
        ("Ctrl+C", help::KEY_CTRL_C),
    ]
    .map(|(key, meaning)| (key, t!(meaning).into_owned()));
    std::iter::once(section_line(&t!(help::SECTION_COMMANDS)))
        .chain(commands.flat_map(|(name, meaning)| help_entry(name, &meaning, width)))
        .chain([Line::raw(""), section_line(&t!(help::SECTION_KEYS))])
        .chain(
            shortcuts
                .iter()
                .flat_map(|(key, meaning)| help_entry(key, meaning, width)),
        )
        .collect()
}

fn help_entry(name: &str, meaning: &str, width: usize) -> Vec<Line<'static>> {
    let name_width = SLASH_COMMANDS
        .iter()
        .map(|command| command.name.width())
        .max()
        .unwrap_or(0)
        + 2;
    wrap_words(meaning, width.saturating_sub(name_width + 2).max(1))
        .into_iter()
        .enumerate()
        .map(|(row, text)| {
            let name = if row == 0 { name } else { "" };
            Line::from(vec![
                Span::styled(format!("  {name:<name_width$}"), text_strong_style()),
                Span::styled(text.text, text_muted_style()),
            ])
        })
        .collect()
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
    let crumb = t!(help::BREADCRUMB);
    let body = render_screen_chrome(
        frame,
        area,
        &["acpc", crumb.as_ref()],
        Vec::new(),
        &hints,
        hit_map,
    );
    hit_map.push_scroll_zone(body, ScrollZone::OverlayList);
    let lines = help_lines(usize::from(body.width.saturating_sub(1)));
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
