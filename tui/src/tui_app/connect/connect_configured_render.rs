use acpc_core::Harness;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use rust_i18n::t;

use super::connect_render::render_pane_header;
use crate::strings::connect;
use crate::tui_app::background::PendingOpKind;
use crate::tui_app::connect_state::{ConnectPane, ConnectScreen};
use crate::tui_app::overlay_state::format_cmd_line;
use crate::tui_app::render::spinner_frame;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    accent_color, ok_color, text_color, text_faint_color, text_muted_color, tool_color,
};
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
        t!(connect::PANE_CONFIGURED).as_ref(),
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

fn configured_pane_rows(
    state: &TuiState,
    connect: &ConnectScreen,
    width: usize,
) -> Vec<ConfiguredPaneRow> {
    let selected_row =
        (connect.active_pane == ConnectPane::Configured).then_some(connect.left_selected);
    let mut rows = vec![
        (
            full_row(
                selected_row == Some(0),
                width,
                t!(connect::ADD_CUSTOM).as_ref(),
                "",
                tool_color(),
                text_faint_color(),
            ),
            HitTarget::ConnectAddCustom,
        ),
        (
            full_row(
                selected_row == Some(1),
                width,
                &registry_sync_label(state, connect),
                "",
                accent_color(),
                text_faint_color(),
            ),
            HitTarget::ConnectSyncRegistry,
        ),
    ];
    if connect.configured.is_empty() {
        rows.push((
            Line::from(Span::styled(
                t!(connect::NO_CLIENTS),
                Style::default().fg(text_faint_color()),
            )),
            HitTarget::ConnectAddCustom,
        ));
    }
    for (index, (id, harness)) in connect.configured.iter().enumerate() {
        let is_active = state.session.harness == *id;
        let (marker, color) = if is_active {
            ("●", ok_color())
        } else {
            (" ", text_color())
        };
        rows.push((
            full_row(
                selected_row == Some(index + 2),
                width,
                &format!("{marker} {id}"),
                &client_detail(state, connect, id, harness),
                color,
                text_muted_color(),
            ),
            HitTarget::ConnectConfiguredRow(index),
        ));
    }
    rows
}

fn registry_sync_label(state: &TuiState, connect: &ConnectScreen) -> String {
    let label = if matches!(
        state.pending_op_kind(),
        Some(PendingOpKind::SyncingRegistry)
    ) {
        t!(connect::SYNCING_REGISTRY, spin = spinner_frame(state))
    } else if connect.registry_synced_at_ms.is_some() {
        t!(connect::REFRESH_REGISTRY)
    } else {
        t!(connect::SYNC_REGISTRY)
    };
    label.into_owned()
}

fn client_detail(state: &TuiState, connect: &ConnectScreen, id: &str, harness: &Harness) -> String {
    let model_tag = harness.default_model().map_or_else(
        || t!(connect::MODEL_TAG_DEFAULT).into_owned(),
        |model| t!(connect::MODEL_TAG, model = model).into_owned(),
    );
    let cached_models = connect.harness_models.get(id).map_or(0, Vec::len);
    let command = format_cmd_line(&harness.command, &harness.args);
    let detail = if cached_models > 0 {
        format!("{model_tag} ({cached_models}) · {command}")
    } else {
        format!("{model_tag} · {command}")
    };
    let probing = matches!(
        state.pending_op_kind(),
        Some(PendingOpKind::ProbingHarness(probing_id)) if probing_id == id
    );
    if probing {
        t!(
            connect::PROBING_INLINE,
            spin = spinner_frame(state),
            right = detail
        )
        .into_owned()
    } else {
        detail
    }
}
