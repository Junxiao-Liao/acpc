use std::time::{Duration, Instant};

use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::clipboard::copy_text;
use crate::tui_app::commands::visible_slash_matches;
use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::pointer_clicks::dispatch_click;
use crate::tui_app::screen_selection::{ScreenSelection, extract_screen_text};
use crate::tui_app::selection::{DragSelection, extract_markdown, line_selection, word_selection};
use crate::tui_app::state::{RenderMetrics, ToastKind, TuiState};
use crate::tui_app::ui_chrome::{DividerId, HitTarget, ScrollZone};

#[derive(Default)]
pub struct PointerState {
    press_origin: Option<(u16, u16)>,
    pending_target: Option<HitTarget>,
    scrollbar_drag: Option<(ScrollZone, u16)>,
    divider_drag: Option<DividerId>,
    dragged: bool,
    last_click: Option<(Instant, HitTarget)>,
    last_transcript_click: Option<(Instant, usize, usize, usize)>,
}

pub fn handle_mouse(
    state: &mut TuiState,
    mouse: MouseEvent,
    metrics: &RenderMetrics,
    pointer: &mut PointerState,
) -> (UiAction, bool) {
    match mouse.kind {
        MouseEventKind::Moved => {
            let target = metrics.hit_map.hit_test(mouse.column, mouse.row).cloned();
            if state.viewport.hover_target != target {
                state.viewport.hover_target = target;
                return (UiAction::None, true);
            }
            (UiAction::None, false)
        }
        MouseEventKind::ScrollUp => {
            if scroll_completion_popup(state, mouse.column, mouse.row, -1, metrics) {
                return (UiAction::None, true);
            }
            let zone = metrics
                .hit_map
                .scroll_zone_at(mouse.column, mouse.row)
                .unwrap_or(ScrollZone::Transcript);
            scroll_zone_by(state, zone, -3, metrics);
            let max_scroll = metrics
                .total_lines
                .saturating_sub(metrics.transcript_area.height as usize);
            let near_top = state.transcript_top(metrics) <= 2;
            if zone == ScrollZone::Transcript
                && max_scroll > 0
                && near_top
                && state.session.session_history.can_load_older()
            {
                return (UiAction::LoadOlderHistory, true);
            }
            (UiAction::None, true)
        }
        MouseEventKind::ScrollDown => {
            if scroll_completion_popup(state, mouse.column, mouse.row, 1, metrics) {
                return (UiAction::None, true);
            }
            let zone = metrics
                .hit_map
                .scroll_zone_at(mouse.column, mouse.row)
                .unwrap_or(ScrollZone::Transcript);
            scroll_zone_by(state, zone, 3, metrics);
            (UiAction::None, true)
        }
        MouseEventKind::Down(MouseButton::Left) => {
            pointer_down(state, mouse.column, mouse.row, metrics, pointer)
        }
        MouseEventKind::Drag(MouseButton::Left) => {
            pointer_drag(state, mouse.column, mouse.row, metrics, pointer)
        }
        MouseEventKind::Up(MouseButton::Left) => {
            pointer_up(state, mouse.column, mouse.row, metrics, pointer)
        }
        _ => (UiAction::None, false),
    }
}

fn pointer_down(
    state: &mut TuiState,
    col: u16,
    row: u16,
    metrics: &RenderMetrics,
    pointer: &mut PointerState,
) -> (UiAction, bool) {
    pointer.press_origin = Some((col, row));
    pointer.pending_target = None;
    pointer.dragged = false;

    if let Some(divider) = metrics.hit_map.divider_at(col, row) {
        pointer.divider_drag = Some(divider.id);
        state.viewport.active_divider_drag = Some(divider.id);
        state.viewport.drag_selection = None;
        state.viewport.screen_selection = None;
        return (UiAction::None, true);
    }

    if let Some((zone, sb)) = metrics.hit_map.scrollbar_at(col, row) {
        state.viewport.drag_selection = None;
        state.viewport.screen_selection = None;
        if sb.is_on_thumb(row) {
            pointer.scrollbar_drag = Some((zone, row.saturating_sub(sb.thumb_top)));
            state.viewport.active_scrollbar_drag = Some(zone);
        } else {
            let offset = sb.page_offset_for_track_click(row);
            set_zone_scroll(state, zone, offset, sb.max_offset);
        }
        return (UiAction::None, true);
    }

    if let Some(target) = metrics.hit_map.hit_test(col, row) {
        pointer.pending_target = Some(target.clone());
        state.viewport.drag_selection = None;
        state.viewport.screen_selection = None;
        return (UiAction::None, true);
    }

    state.viewport.drag_selection = None;
    state.viewport.screen_selection = None;
    (UiAction::None, true)
}

fn pointer_drag(
    state: &mut TuiState,
    col: u16,
    row: u16,
    metrics: &RenderMetrics,
    pointer: &mut PointerState,
) -> (UiAction, bool) {
    if let Some(div_id) = pointer.divider_drag {
        if let Some(div) = metrics.hit_map.divider_by_id(div_id)
            && div.container.width > 10
        {
            let rel = col.saturating_sub(div.container.x) as u32;
            let pct = ((rel * 100) / div.container.width as u32) as u16;
            match div_id {
                DividerId::MainWorkers => state.viewport.workers_split_pct = pct.clamp(35, 82),
                DividerId::ConnectSplit => state.viewport.connect_split_pct = pct.clamp(30, 70),
            }
            return (UiAction::None, true);
        }
        return (UiAction::None, false);
    }

    if let Some((zone, grab_offset)) = pointer.scrollbar_drag {
        if let Some(sb) = metrics.hit_map.scrollbar_for_zone(zone) {
            let offset = sb.offset_for_row(row, grab_offset);
            set_zone_scroll(state, zone, offset, sb.max_offset);
            return (UiAction::None, true);
        }
        return (UiAction::None, false);
    }

    let Some(origin) = pointer.press_origin else {
        return (UiAction::None, false);
    };
    if origin == (col, row) && !pointer.dragged {
        return (UiAction::None, false);
    }
    pointer.dragged = true;
    pointer.pending_target = None;

    if state.viewport.drag_selection.is_none() && state.viewport.screen_selection.is_none() {
        if state.overlay.overlay.is_none() && point_in_transcript(origin.0, origin.1, metrics) {
            let (line, c) = transcript_pos(origin.0, origin.1, metrics);
            state.viewport.drag_selection = Some(DragSelection::start(line, c));
        } else {
            let bounds = selection_bounds(origin.0, origin.1, metrics);
            state.viewport.screen_selection = Some(ScreenSelection::start(origin.1, origin.0, bounds));
        }
    }
    update_selection(state, col, row, metrics, false);
    (UiAction::None, true)
}

fn selection_bounds(col: u16, row: u16, metrics: &RenderMetrics) -> ratatui::layout::Rect {
    if let Some(region) = metrics.hit_map.overlay_selection_at(col, row) {
        let zone = metrics.hit_map.scroll_zone_at(col, row);
        let scrollbar = zone.and_then(|zone| metrics.hit_map.scrollbar_for_zone(zone));
        if let Some(scrollbar) = scrollbar
            && scrollbar.track_rect.x >= region.x
            && scrollbar.track_rect.x < region.right()
        {
            return ratatui::layout::Rect::new(
                region.x,
                region.y,
                scrollbar.track_rect.x.saturating_sub(region.x),
                region.height,
            );
        }
        return region;
    }
    let inside = |rect: ratatui::layout::Rect| {
        rect.width > 0
            && rect.height > 0
            && col >= rect.x
            && col < rect.x + rect.width
            && row >= rect.y
            && row < rect.y + rect.height
    };
    if let Some(workers) = metrics.workers_area
        && inside(workers)
    {
        return workers;
    }
    if inside(metrics.transcript_area) {
        return metrics.transcript_area;
    }
    if inside(metrics.composer_area) {
        return metrics.composer_area;
    }
    metrics.screen_area
}

fn pointer_up(
    state: &mut TuiState,
    col: u16,
    row: u16,
    metrics: &RenderMetrics,
    pointer: &mut PointerState,
) -> (UiAction, bool) {
    if pointer.divider_drag.take().is_some() {
        state.viewport.active_divider_drag = None;
        pointer.press_origin = None;
        return (UiAction::None, true);
    }
    if pointer.scrollbar_drag.take().is_some() {
        state.viewport.active_scrollbar_drag = None;
        pointer.press_origin = None;
        return (UiAction::None, true);
    }

    if pointer.dragged {
        update_selection(state, col, row, metrics, true);
        if let Some(sel) = state.viewport.drag_selection
            && let Some(text) = extract_markdown(&metrics.transcript_cache.lines, &sel)
        {
            let _ = copy_text(&text);
            let lines = text.lines().count().max(1);
            let chars = text.chars().count();
            state.set_toast(
                t!(app::COPIED_LINES_CHARS, lines = lines, chars = chars).into_owned(),
                ToastKind::Success,
            );
        } else if let Some(sel) = state.viewport.screen_selection.take()
            && let Some(buf) = metrics.frame_buffer.as_ref()
            && let Some(text) = extract_screen_text(buf, &sel)
        {
            let _ = copy_text(&text);
            let lines = text.lines().count().max(1);
            let chars = text.chars().count();
            state.set_toast(
                t!(app::COPIED_LINES_CHARS, lines = lines, chars = chars).into_owned(),
                ToastKind::Success,
            );
        }
        pointer.press_origin = None;
        pointer.dragged = false;
        return (UiAction::None, true);
    }

    if let Some(pending) = pointer.pending_target.take() {
        pointer.press_origin = None;
        pointer.last_transcript_click = None;
        if metrics.hit_map.hit_test(col, row) == Some(&pending) {
            let now = Instant::now();
            let is_double = pointer.last_click.as_ref().is_some_and(|(when, prev)| {
                prev == &pending && now.duration_since(*when) <= Duration::from_millis(400)
            });
            pointer.last_click = if is_double {
                None
            } else {
                Some((now, pending.clone()))
            };
            let action = dispatch_click(state, pending, is_double, metrics, col, row);
            return (action, true);
        }
        return (UiAction::None, true);
    }

    if state.overlay.overlay.is_none() && point_in_transcript(col, row, metrics) {
        let (line, c) = transcript_pos(col, row, metrics);
        let now = Instant::now();
        let count = pointer
            .last_transcript_click
            .as_ref()
            .filter(|(when, prev_line, prev_col, _)| {
                now.duration_since(*when) <= Duration::from_millis(400)
                    && *prev_line == line
                    && prev_col.abs_diff(c) <= 1
            })
            .map(|(_, _, _, cnt)| (*cnt + 1).min(3))
            .unwrap_or(1);
        pointer.last_transcript_click = Some((now, line, c, count));
        if count >= 2
            && let Some(rendered) = metrics.transcript_cache.lines.get(line)
            && let Some((start, end)) = if count == 2 {
                word_selection(rendered, c)
            } else {
                line_selection(rendered)
            }
        {
            let mut sel = DragSelection::start(line, start);
            sel.finish(line, end);
            state.viewport.drag_selection = Some(sel);
            state.viewport.screen_selection = None;
            if let Some(text) = extract_markdown(&metrics.transcript_cache.lines, &sel) {
                let _ = copy_text(&text);
                let label = if count == 2 {
                    t!(app::WORD)
                } else {
                    t!(app::LINE)
                };
                state.set_toast(
                    t!(app::COPIED_LABEL, label = label).into_owned(),
                    ToastKind::Success,
                );
            }
        }
    }

    pointer.press_origin = None;
    pointer.dragged = false;
    (UiAction::None, true)
}

fn scroll_completion_popup(
    state: &mut TuiState,
    col: u16,
    row: u16,
    delta: isize,
    metrics: &RenderMetrics,
) -> bool {
    let Some(target) = metrics.hit_map.hit_test(col, row) else {
        return false;
    };
    match target {
        HitTarget::SlashItem(_) => {
            let matches = visible_slash_matches(
                state.composer.editor.text(),
                &state.session.controls,
                &state.session.harness,
                state.composer.slash_popup_dismissed.as_deref(),
            );
            if matches.is_empty() {
                return false;
            }
            state.composer.slash_selected = state.composer.slash_selected.min(matches.len() - 1);
            if delta < 0 {
                state.composer.slash_selected = state.composer.slash_selected.saturating_sub(1);
            } else if state.composer.slash_selected + 1 < matches.len() {
                state.composer.slash_selected += 1;
            }
            true
        }
        HitTarget::FileCompletion(_) => {
            let Some(token) = crate::tui_app::file_completion::at_token_at_cursor(
                state.composer.editor.text(),
                state.composer.editor.cursor(),
            ) else {
                return false;
            };
            let Some(index) = state.composer.file_index.as_ref() else {
                return false;
            };
            let count = crate::tui_app::file_completion::match_files(&token.query, index, 8).len();
            if count == 0 {
                return false;
            }
            state.composer.file_popup_selected = state.composer.file_popup_selected.min(count - 1);
            if delta < 0 {
                state.composer.file_popup_selected = state.composer.file_popup_selected.saturating_sub(1);
            } else if state.composer.file_popup_selected + 1 < count {
                state.composer.file_popup_selected += 1;
            }
            true
        }
        _ => false,
    }
}

fn scroll_zone_by(state: &mut TuiState, zone: ScrollZone, delta: isize, metrics: &RenderMetrics) {
    let max_scroll = metrics
        .hit_map
        .scrollbar_for_zone(zone)
        .map(|scrollbar| scrollbar.max_offset)
        .unwrap_or_else(|| match zone {
            ScrollZone::Transcript => metrics
                .total_lines
                .saturating_sub(metrics.transcript_area.height as usize),
            _ => 0,
        });
    let apply = |current: usize| {
        if delta < 0 {
            current.saturating_sub((-delta) as usize)
        } else {
            current.saturating_add(delta as usize).min(max_scroll)
        }
    };
    match zone {
        ScrollZone::Transcript => {
            state.scroll_transcript_by(metrics, delta);
        }
        ScrollZone::Approval => {
            let current = metrics
                .hit_map
                .scrollbar_for_zone(zone)
                .map(|scrollbar| scrollbar.offset)
                .unwrap_or(state.overlay.approval_scroll);
            state.overlay.approval_scroll = apply(current);
        }
        ScrollZone::Form => {
            if let Some(Overlay::Form(form)) = state.overlay.overlay.as_mut()
                && let crate::tui_app::form_state::FormLayout::Questions(qform) =
                    &mut form.layout
            {
                let current = metrics
                    .hit_map
                    .scrollbar_for_zone(zone)
                    .map(|scrollbar| scrollbar.offset)
                    .unwrap_or(qform.scroll);
                qform.scroll = apply(current);
                qform.follow_focus = false;
            }
        }
        ScrollZone::Workers => state.streaming.workers_scroll = apply(state.streaming.workers_scroll),
        ScrollZone::ConnectLeft => {
            if let Some(Overlay::Connect(connect)) = state.overlay.overlay.as_mut() {
                connect.left_scroll = apply(connect.left_scroll);
            }
        }
        ScrollZone::ConnectRight => {
            if let Some(Overlay::Connect(connect)) = state.overlay.overlay.as_mut() {
                connect.right_scroll = apply(connect.right_scroll);
            }
        }
        ScrollZone::Tiers => {
            crate::tui_app::pointer_tiers_clicks::scroll_tiers_focus(state, delta.signum());
        }
        ScrollZone::OverlayList => match state.overlay.overlay.as_mut() {
            Some(Overlay::Help { scroll })
            | Some(Overlay::ModePicker { scroll, .. })
            | Some(Overlay::Sessions { scroll, .. })
            | Some(Overlay::WorkerInspector { scroll, .. }) => {
                *scroll = apply(*scroll);
            }
            Some(Overlay::ModelPicker(picker)) => {
                picker.scroll = apply(picker.scroll);
            }
            _ => {}
        },
    }
}

fn set_zone_scroll(state: &mut TuiState, zone: ScrollZone, offset: usize, max_offset: usize) {
    let clamped = offset.min(max_offset);
    match zone {
        ScrollZone::Transcript => {
            state.viewport.scroll_top = clamped;
            state.viewport.follow_tail = clamped >= max_offset;
        }
        ScrollZone::Approval => state.overlay.approval_scroll = clamped,
        ScrollZone::Form => {
            if let Some(Overlay::Form(form)) = state.overlay.overlay.as_mut()
                && let crate::tui_app::form_state::FormLayout::Questions(qform) =
                    &mut form.layout
            {
                qform.scroll = clamped;
                qform.follow_focus = false;
            }
        }
        ScrollZone::Workers => state.streaming.workers_scroll = clamped,
        ScrollZone::ConnectLeft => {
            if let Some(Overlay::Connect(connect)) = state.overlay.overlay.as_mut() {
                connect.left_scroll = clamped;
            }
        }
        ScrollZone::ConnectRight => {
            if let Some(Overlay::Connect(connect)) = state.overlay.overlay.as_mut() {
                connect.right_scroll = clamped;
            }
        }
        ScrollZone::Tiers => {
            let _ = clamped;
        }
        ScrollZone::OverlayList => match state.overlay.overlay.as_mut() {
            Some(Overlay::Help { scroll })
            | Some(Overlay::ModePicker { scroll, .. })
            | Some(Overlay::Sessions { scroll, .. })
            | Some(Overlay::WorkerInspector { scroll, .. }) => {
                *scroll = clamped;
            }
            Some(Overlay::ModelPicker(picker)) => {
                picker.scroll = clamped;
            }
            _ => {}
        },
    }
}

fn point_in_transcript(col: u16, row: u16, metrics: &RenderMetrics) -> bool {
    let area = metrics.transcript_area;
    area.height > 0
        && !metrics.transcript_cache.lines.is_empty()
        && row >= area.y
        && row < area.y + area.height
        && col >= area.x
        && col < area.x + area.width
}

fn transcript_pos(col: u16, row: u16, metrics: &RenderMetrics) -> (usize, usize) {
    let area = metrics.transcript_area;
    let clamped_row = row.clamp(area.y, area.y + area.height.saturating_sub(1));
    let clamped_col = col.clamp(area.x, area.x + area.width.saturating_sub(1));
    let rel_row = clamped_row.saturating_sub(area.y) as usize;
    let abs_line =
        (metrics.start_line + rel_row).min(metrics.transcript_cache.lines.len().saturating_sub(1));
    (abs_line, clamped_col.saturating_sub(area.x) as usize)
}

fn update_selection(
    state: &mut TuiState,
    col: u16,
    row: u16,
    metrics: &RenderMetrics,
    finish: bool,
) {
    if state.viewport.drag_selection.is_some() && !metrics.transcript_cache.lines.is_empty() {
        let (line, c) = transcript_pos(col, row, metrics);
        if let Some(sel) = state.viewport.drag_selection.as_mut() {
            if finish {
                sel.finish(line, c);
            } else {
                sel.update(line, c);
            }
        }
    } else if let Some(sel) = state.viewport.screen_selection.as_mut() {
        if finish {
            sel.finish(row, col);
        } else {
            sel.update(row, col);
        }
    }
}
