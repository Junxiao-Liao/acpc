use acpc_protocol::hidden_characters::remove_hidden_characters;
use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::Span;
use ratatui::widgets::{Block, Paragraph};
use unicode_width::UnicodeWidthStr;

use super::main_screen::render_main_screen;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::render::popups::message_rows::render_messages_over_a_screen;
use crate::tui_app::render_board::render_board_view;
use crate::tui_app::render_overlays::render_overlay;
use crate::tui_app::render_worker_inspector::render_worker_inspector;
use crate::tui_app::screen_selection::apply_screen_highlight;
use crate::tui_app::state::{RenderMetrics, TuiState};
use crate::tui_app::theme::{SPINNER, canvas_bg};
use crate::tui_app::ui_chrome::HitMap;
use crate::tui_app::ui_hover::apply_hover_highlight;

pub(crate) fn draw(frame: &mut Frame<'_>, state: &TuiState, metrics: &mut RenderMetrics) {
    metrics.hit_map = HitMap::default();
    let area = frame.area();
    metrics.screen_area = area;
    if area.width < 12 || area.height < 6 {
        return;
    }
    frame.render_widget(
        Block::default().style(Style::default().bg(canvas_bg())),
        area,
    );

    if !state
        .overlay
        .overlay
        .as_ref()
        .is_some_and(hides_main_screen)
    {
        render_main_screen(frame, area, state, metrics);
    }
    if let Some(overlay) = &state.overlay.overlay {
        render_worker_inspector(frame, area, state, metrics);
        render_board_view(frame, area, state, metrics);
        render_overlay(frame, area, state, overlay, &mut metrics.hit_map);
        render_messages_over_a_screen(frame, area, state, overlay, &mut metrics.hit_map);
    }

    remove_hidden_characters_from_screen(frame.buffer_mut());
    metrics.hit_map.keep_only_drawn_parts(frame.buffer_mut());
    metrics.frame_buffer = Some(frame.buffer_mut().clone());
    if state.viewport.screen_selection.is_some() {
        apply_screen_highlight(frame.buffer_mut(), state.viewport.screen_selection.as_ref());
    }
    apply_hover_highlight(
        frame.buffer_mut(),
        &metrics.hit_map,
        state.viewport.hover_target.as_ref(),
    );
}

fn remove_hidden_characters_from_screen(buffer: &mut Buffer) {
    for cell in &mut buffer.content {
        if !cell.symbol().is_ascii() {
            let visible = remove_hidden_characters(cell.symbol()).into_owned();
            cell.set_symbol(if visible.is_empty() { " " } else { &visible });
        }
    }
}

fn hides_main_screen(overlay: &Overlay) -> bool {
    match overlay {
        Overlay::ModelPicker(picker) => picker
            .return_overlay
            .as_deref()
            .is_some_and(is_fullscreen_overlay),
        other => is_fullscreen_overlay(other),
    }
}

pub(super) fn is_fullscreen_overlay(overlay: &Overlay) -> bool {
    matches!(
        overlay,
        Overlay::Setup(_)
            | Overlay::Help { .. }
            | Overlay::WorkerInspector { .. }
            | Overlay::Board(_)
            | Overlay::Research(_)
            | Overlay::Tree(_)
    )
}

pub(crate) fn spinner_frame(state: &TuiState) -> &'static str {
    SPINNER
        .get((state.viewport.tick as usize) % SPINNER.len())
        .copied()
        .unwrap_or_default()
}

pub(crate) fn render_hairline(frame: &mut Frame<'_>, area: Rect, color: Color) {
    if area.height == 0 {
        return;
    }
    frame.render_widget(
        Paragraph::new(Span::styled(
            "─".repeat(area.width as usize),
            Style::default().fg(color),
        )),
        area,
    );
}

pub(crate) fn pad_width(text: &str, width: usize) -> String {
    let used = text.width();
    if used >= width {
        return text.to_owned();
    }
    format!("{}{}", text, " ".repeat(width - used))
}

pub(crate) fn truncate_width(text: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    if text.width() <= width {
        return text.to_owned();
    }
    if width == 1 {
        return "…".to_owned();
    }
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let ch_w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + ch_w + 1 > width {
            break;
        }
        out.push(ch);
        used += ch_w;
    }
    out.push('…');
    out
}

pub(crate) fn keep_end(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_owned();
    }
    let mut start = text.len();
    let mut used = 1usize;
    for (index, ch) in text.char_indices().rev() {
        used += unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if used > width {
            break;
        }
        start = index;
    }
    format!("…{}", &text[start..])
}

pub(super) fn short_model_id(model: &str) -> &str {
    model
        .rsplit('/')
        .next()
        .filter(|part| !part.is_empty())
        .unwrap_or(model)
}
