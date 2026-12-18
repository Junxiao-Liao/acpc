use acpc_protocol::capabilities::SessionConfigChoice;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::widgets::Paragraph;

use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{ok_color, text_color, text_muted_color};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, ScrollZone, full_row, render_dock_chrome, render_scrollbar,
};

#[allow(clippy::too_many_arguments)]
pub fn render_switch_dock(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    harnesses: &[String],
    selected: usize,
    scroll: usize,
    hit_map: &mut HitMap,
) {
    let desired = (harnesses.len().clamp(3, 10) + 2) as u16;
    let inner = render_dock_chrome(
        frame,
        area,
        desired,
        "Switch Harness",
        "Enter switch · Esc close",
        hit_map,
    );
    hit_map.push_scroll_zone(inner, ScrollZone::OverlayList);
    let list_y = inner.y;
    let view_h = inner.height as usize;
    let content_w = inner.width.saturating_sub(1) as usize;
    let max_scroll = harnesses.len().saturating_sub(view_h);
    let mut start = scroll.min(max_scroll);
    if selected < start {
        start = selected;
    } else if view_h > 0 && selected >= start + view_h {
        start = (selected + 1).saturating_sub(view_h).min(max_scroll);
    }
    let mut lines = Vec::new();
    for (offset, id) in harnesses.iter().skip(start).take(view_h).enumerate() {
        let abs = start + offset;
        let active = id == &state.harness;
        lines.push(full_row(
            abs == selected,
            content_w,
            id,
            if active { "active" } else { "handoff" },
            if active { ok_color() } else { text_color() },
            text_muted_color(),
        ));
        hit_map.push_target(
            Rect::new(
                inner.x,
                list_y + offset as u16,
                inner.width.saturating_sub(1),
                1,
            ),
            HitTarget::PickerRow(abs),
        );
    }
    frame.render_widget(
        Paragraph::new(lines),
        Rect::new(inner.x, list_y, inner.width.saturating_sub(1), inner.height),
    );
    if let Some(sb) = render_scrollbar(
        frame,
        inner,
        harnesses.len(),
        view_h,
        start,
        state.active_scrollbar_drag == Some(ScrollZone::OverlayList),
    ) {
        hit_map.push_scrollbar(ScrollZone::OverlayList, sb);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_mode_picker_dock(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    modes: &[SessionConfigChoice],
    native: bool,
    selected: usize,
    scroll: usize,
    hit_map: &mut HitMap,
) {
    let desired = (modes.len().clamp(3, 10) + 2) as u16;
    let title = if native {
        "Execution Mode · Native ACP"
    } else {
        "Execution Mode · Client Policy"
    };
    let inner = render_dock_chrome(
        frame,
        area,
        desired,
        title,
        "Enter select · Shift+Tab cycle · Esc close",
        hit_map,
    );
    hit_map.push_scroll_zone(inner, ScrollZone::OverlayList);
    let view_h = inner.height as usize;
    let content_w = inner.width.saturating_sub(1) as usize;
    let max_scroll = modes.len().saturating_sub(view_h);
    let mut start = scroll.min(max_scroll);
    if selected < start {
        start = selected;
    } else if view_h > 0 && selected >= start + view_h {
        start = (selected + 1).saturating_sub(view_h).min(max_scroll);
    }
    let current = crate::tui_app::preference_actions::effective_mode_id(state);
    let mut lines = Vec::new();
    for (offset, choice) in modes.iter().skip(start).take(view_h).enumerate() {
        let abs = start + offset;
        let active = choice.value.eq_ignore_ascii_case(&current);
        let left = if active {
            format!("★ {}", choice.name)
        } else {
            choice.name.clone()
        };
        let right = choice
            .description
            .as_deref()
            .filter(|desc| !desc.is_empty())
            .map(|desc| format!("{} · {desc}", choice.value))
            .unwrap_or_else(|| choice.value.clone());
        lines.push(full_row(
            abs == selected,
            content_w,
            &left,
            &right,
            if active { ok_color() } else { text_color() },
            text_muted_color(),
        ));
        hit_map.push_target(
            Rect::new(
                inner.x,
                inner.y + offset as u16,
                inner.width.saturating_sub(1),
                1,
            ),
            HitTarget::PickerRow(abs),
        );
    }
    frame.render_widget(
        Paragraph::new(lines),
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
        modes.len(),
        view_h,
        start,
        state.active_scrollbar_drag == Some(ScrollZone::OverlayList),
    ) {
        hit_map.push_scrollbar(ScrollZone::OverlayList, sb);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_tier_picker_dock(
    frame: &mut Frame<'_>,
    area: Rect,
    rows: &[crate::tui_app::overlay_state::TierTargetRow],
    command_label: &str,
    selected: usize,
    scroll: usize,
    hit_map: &mut HitMap,
) {
    let desired = (rows.len().clamp(3, 8) + 3) as u16;
    let inner = render_dock_chrome(
        frame,
        area,
        desired,
        command_label,
        "Enter select · Esc close",
        hit_map,
    );
    hit_map.push_scroll_zone(inner, ScrollZone::OverlayList);
    let view_h = inner.height as usize;
    let content_w = inner.width.saturating_sub(1) as usize;
    let max_scroll = rows.len().saturating_sub(view_h);
    let mut start = scroll.min(max_scroll);
    if selected < start {
        start = selected;
    } else if view_h > 0 && selected >= start + view_h {
        start = (selected + 1).saturating_sub(view_h).min(max_scroll);
    }
    let mut lines = Vec::new();
    for (offset, row) in rows.iter().skip(start).take(view_h).enumerate() {
        let abs = start + offset;
        let left = format!("{} · {}", row.tier.label(), row.harness_id);
        let model = row.model_id.as_deref().unwrap_or("(harness default)");
        let right = match row.effort.as_deref() {
            Some(effort) => format!("{model} · effort {effort}"),
            None => model.to_owned(),
        };
        lines.push(full_row(
            abs == selected,
            content_w,
            &left,
            &right,
            text_color(),
            text_muted_color(),
        ));
        hit_map.push_target(
            Rect::new(
                inner.x,
                inner.y + offset as u16,
                inner.width.saturating_sub(1),
                1,
            ),
            HitTarget::PickerRow(abs),
        );
    }
    frame.render_widget(
        Paragraph::new(lines),
        Rect::new(
            inner.x,
            inner.y,
            inner.width.saturating_sub(1),
            inner.height,
        ),
    );
}

#[allow(clippy::too_many_arguments)]
pub fn render_effort_picker_dock(
    frame: &mut Frame<'_>,
    area: Rect,
    tier: acpc_protocol::orchestration::Tier,
    harness_id: &str,
    options: &[SessionConfigChoice],
    selected: usize,
    scroll: usize,
    hit_map: &mut HitMap,
) {
    let desired = (options.len().clamp(3, 10) + 2) as u16;
    let title = format!("{} Effort · {harness_id}", tier.label());
    let inner = render_dock_chrome(
        frame,
        area,
        desired,
        &title,
        "Enter select · Esc close",
        hit_map,
    );
    hit_map.push_scroll_zone(inner, ScrollZone::OverlayList);
    let view_h = inner.height as usize;
    let content_w = inner.width.saturating_sub(1) as usize;
    let max_scroll = options.len().saturating_sub(view_h);
    let mut start = scroll.min(max_scroll);
    if selected < start {
        start = selected;
    } else if view_h > 0 && selected >= start + view_h {
        start = (selected + 1).saturating_sub(view_h).min(max_scroll);
    }
    let mut lines = Vec::new();
    for (offset, choice) in options.iter().skip(start).take(view_h).enumerate() {
        let abs = start + offset;
        let right = choice
            .description
            .as_deref()
            .unwrap_or(choice.value.as_str());
        lines.push(full_row(
            abs == selected,
            content_w,
            &choice.name,
            right,
            text_color(),
            text_muted_color(),
        ));
        hit_map.push_target(
            Rect::new(
                inner.x,
                inner.y + offset as u16,
                inner.width.saturating_sub(1),
                1,
            ),
            HitTarget::PickerRow(abs),
        );
    }
    frame.render_widget(
        Paragraph::new(lines),
        Rect::new(
            inner.x,
            inner.y,
            inner.width.saturating_sub(1),
            inner.height,
        ),
    );
}
