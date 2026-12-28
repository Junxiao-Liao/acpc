use std::borrow::Cow;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier};
use ratatui::text::Span;
use ratatui::widgets::Paragraph;
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use crate::strings::{app, commands, research};
use crate::tui_app::commands::visible_slash_matches;
use crate::tui_app::editor::RenderedComposer;
use crate::tui_app::render::popups::file_popup::render_file_popup;
use crate::tui_app::render::{render_hairline, spinner_frame};
use crate::tui_app::render_popups::{SlashPopup, render_slash_popup};
use crate::tui_app::state::{RenderMetrics, TuiState};
use crate::tui_app::theme::{accent_color, accent_style, border_color, border_focus_color};
use crate::tui_app::transcript_folds::line_count_label;
use crate::tui_app::ui_chrome::{HitMap, HitTarget};

pub(super) fn render_composer_rule(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    metrics: &mut RenderMetrics,
) {
    render_hairline(frame, area, composer_rule_color(state));
    render_jump_to_end(frame, area, state, metrics);
}

fn composer_rule_color(state: &TuiState) -> Color {
    if state.session.active_turn.is_some()
        || state.notifications.pending_op.is_some()
        || state.session_is_starting()
    {
        accent_color()
    } else if state.overlay.overlay.is_none() {
        border_focus_color()
    } else {
        border_color()
    }
}

fn render_jump_to_end(
    frame: &mut Frame<'_>,
    rule_area: Rect,
    state: &TuiState,
    metrics: &mut RenderMetrics,
) {
    let max_scroll = metrics
        .total_lines
        .saturating_sub(metrics.transcript_area.height as usize);
    let lines_below = state.transcript_lines_below(metrics).min(max_scroll);
    if lines_below == 0 {
        return;
    }
    let jump = t!(app::LINES_BELOW, lines = line_count_label(lines_below)).into_owned();
    let jump_width = jump.width() as u16;
    if rule_area.width <= jump_width + 2 {
        return;
    }
    let jump_area = Rect::new(
        rule_area.x + rule_area.width - jump_width - 1,
        rule_area.y,
        jump_width,
        1,
    );
    metrics
        .hit_map
        .push_target(jump_area, HitTarget::StatusScrollBottom);
    frame.render_widget(
        Paragraph::new(Span::styled(
            jump,
            accent_style().add_modifier(Modifier::BOLD),
        )),
        jump_area,
    );
}

fn composer_placeholder(state: &TuiState) -> Cow<'static, str> {
    if state.session.harness.is_empty() {
        t!(app::PLACEHOLDER_CONNECT)
    } else if !state.session.session_connected {
        t!(app::PLACEHOLDER_START)
    } else if state.approval_has_focus()
        || !state.composer_has_focus()
        || state.session.cancelling_turn
    {
        t!(app::PLACEHOLDER_WITHOUT_FOCUS)
    } else if state.research_takes_text() {
        t!(research::PLACEHOLDER_ADD)
    } else if state.session.active_turn.is_some() && !state.researches() {
        if state.session.controls.takes_input_during_turn {
            t!(app::PLACEHOLDER_ADD_TO_TURN)
        } else {
            t!(app::PLACEHOLDER_REPLACE_TURN)
        }
    } else {
        t!(app::PLACEHOLDER_DEFAULT)
    }
}

pub(super) fn render_composer(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    metrics: &mut RenderMetrics,
) -> Option<RenderedComposer> {
    if area.height == 0 || area.width == 0 {
        return None;
    }
    let is_open = state.overlay.overlay.is_none();
    let rendered = state.composer.editor.render(
        area.width as usize,
        area.height as usize,
        is_open && state.composer_has_focus(),
        composer_placeholder(state).as_ref(),
    );
    frame.render_widget(Paragraph::new(rendered.lines.clone()), area);
    if is_open {
        metrics.hit_map.push_target(area, HitTarget::Composer);
    }
    Some(rendered)
}

pub(super) fn render_completion_popup(
    frame: &mut Frame<'_>,
    anchor: Rect,
    state: &TuiState,
    hit_map: &mut HitMap,
) {
    let matches = visible_slash_matches(
        state.composer.editor.text(),
        &state.session.controls,
        &state.session.harness,
        state.composer.slash_popup_dismissed.as_deref(),
    );
    if matches.is_empty() {
        render_file_popup(frame, anchor, state, hit_map);
    } else {
        render_slash_popup(
            frame,
            anchor,
            &SlashPopup {
                input: state.composer.editor.text(),
                matches: &matches,
                selected: state.composer.slash_selected,
                loading: loading_commands(state),
            },
            hit_map,
        );
    }
}

fn loading_commands(state: &TuiState) -> Option<String> {
    let types_a_name = !state.composer.editor.text().contains(char::is_whitespace);
    (types_a_name && state.session_is_starting() && state.session.controls.commands.is_empty())
        .then(|| {
            let harness = state.session.harness.as_str();
            let text = t!(commands::LOADING_HARNESS_COMMANDS, harness = harness);
            format!("{} {text}", spinner_frame(state))
        })
}

pub(super) fn place_composer_cursor(
    frame: &mut Frame<'_>,
    area: Rect,
    rendered: &RenderedComposer,
) {
    let column = area
        .x
        .saturating_add(rendered.cursor_col)
        .min(area.right().saturating_sub(1));
    let row = area
        .y
        .saturating_add(rendered.cursor_row)
        .min(area.bottom().saturating_sub(1));
    frame.set_cursor_position((column, row));
}
