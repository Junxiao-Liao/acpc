use std::borrow::Cow;
use std::path::Path;

use acpc_core::Harness;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use super::connect_render::render_pane_header;
use crate::strings::connect;
use crate::tui_app::connect_state::{ConnectPane, ConnectScreen};
use crate::tui_app::overlay_state::format_cmd_line;
use crate::tui_app::render::{pad_width, truncate_width};
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{ok_color, text_color, text_faint_color, text_muted_color, tool_color};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, ScrollZone, full_row, render_scrollbar, scroll_to_selection,
};

type ConfiguredPaneRow = (Line<'static>, HitTarget);

pub(super) fn render_configured_pane(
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
        &pane_title(connect),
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

    let row_area_width = inner.width.saturating_sub(1);
    let rows = configured_pane_rows(state, connect, row_area_width as usize);
    let total_rows = rows.len();
    let viewport_rows = inner.height as usize;
    let scroll = if focused {
        scroll_to_selection(
            connect.left_scroll,
            connect.left_selected,
            total_rows,
            viewport_rows,
        )
    } else {
        connect
            .left_scroll
            .min(total_rows.saturating_sub(viewport_rows))
    };
    let mut visible_lines = Vec::with_capacity(viewport_rows);
    for (offset, (line, target)) in rows
        .into_iter()
        .skip(scroll)
        .take(viewport_rows)
        .enumerate()
    {
        hit_map.push_target(
            Rect::new(inner.x, inner.y + offset as u16, row_area_width, 1),
            target,
        );
        visible_lines.push(line);
    }
    frame.render_widget(
        Paragraph::new(visible_lines),
        Rect::new(inner.x, inner.y, row_area_width, inner.height),
    );
    if let Some(sb) = render_scrollbar(
        frame,
        inner,
        total_rows,
        viewport_rows,
        scroll,
        state.viewport.active_scrollbar_drag == Some(ScrollZone::ConnectLeft),
    ) {
        hit_map.push_scrollbar(ScrollZone::ConnectLeft, sb);
    }
}

fn pane_title(connect: &ConnectScreen) -> Cow<'static, str> {
    match connect.configured.len() {
        0 => t!(connect::PANE_CONFIGURED),
        _ if connect.loading => t!(connect::PANE_CONFIGURED),
        count => t!(connect::PANE_CONFIGURED_COUNT, count = count),
    }
}

fn configured_pane_rows(
    state: &TuiState,
    connect: &ConnectScreen,
    width: usize,
) -> Vec<ConfiguredPaneRow> {
    let selected_row =
        (connect.active_pane == ConnectPane::Configured).then_some(connect.left_selected);
    let action_row = |index: usize, label: &str, target: HitTarget| {
        let line = full_row(
            selected_row == Some(index),
            width,
            &t!(label),
            "",
            tool_color(),
            text_faint_color(),
        );
        (line, target)
    };
    let sync_label = if connect.registry_synced_at_ms.is_some() {
        connect::REFRESH_REGISTRY
    } else {
        connect::SYNC_REGISTRY
    };
    let names_width = connect
        .configured
        .iter()
        .map(|(id, _)| id.width())
        .max()
        .unwrap_or_default()
        .min(width * 3 / 5);
    let harness_rows = connect
        .configured
        .iter()
        .enumerate()
        .map(|(index, (id, harness))| {
            let (marker, color) = if state.session.harness == *id {
                ("●", ok_color())
            } else {
                (" ", text_color())
            };
            let detail_width = width.saturating_sub(names_width.max(id.width()) + 6);
            let line = full_row(
                selected_row == Some(index + 2),
                width,
                &format!("{marker} {}", pad_width(id, names_width)),
                &truncate_width(&harness_detail(harness), detail_width),
                color,
                text_muted_color(),
            );
            (line, HitTarget::ConnectConfiguredRow(index))
        });
    [
        action_row(0, connect::ADD_CUSTOM, HitTarget::ConnectAddCustom),
        action_row(1, sync_label, HitTarget::ConnectSyncRegistry),
    ]
    .into_iter()
    .chain(harness_rows)
    .collect()
}

fn harness_detail(harness: &Harness) -> String {
    let program = Path::new(&harness.command)
        .file_name()
        .map_or(Cow::Borrowed(harness.command.as_str()), |name| {
            name.to_string_lossy()
        });
    let command = format_cmd_line(&program, &harness.args);
    harness
        .default_model()
        .map(str::to_owned)
        .into_iter()
        .chain([command])
        .collect::<Vec<_>>()
        .join(" · ")
}
