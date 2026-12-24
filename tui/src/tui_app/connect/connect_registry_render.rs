use acpc_core::{RegistryAgentCandidate, RegistryResolution};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
use rust_i18n::t;

use super::connect_render::render_pane_header;
use crate::strings::connect;
use crate::tui_app::background::PendingOpKind;
use crate::tui_app::connect_state::{ConnectPane, ConnectScreen};
use crate::tui_app::overlay_state::format_cmd_line;
use crate::tui_app::render::spinner_frame;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    accent_color, ok_color, row_focus_bg, surface_bg, text_faint_color, text_muted_color,
    warn_color,
};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, ScrollZone, full_row, render_scrollbar, scroll_to_selection,
};

const FILTER_LABEL_WIDTH: u16 = 13;

pub(super) fn render_registry_pane(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    connect: &ConnectScreen,
    hit_map: &mut HitMap,
) {
    let focused = connect.active_pane == ConnectPane::Registry;
    hit_map.push_scroll_zone(area, ScrollZone::ConnectRight);
    let title = match connect.registry_synced_at_ms {
        Some(_) => t!(
            connect::PANE_REGISTRY_COUNT,
            count = connect.registry_agents.len()
        )
        .into_owned(),
        None => t!(connect::PANE_REGISTRY).into_owned(),
    };
    render_pane_header(
        frame,
        Rect::new(area.x, area.y, area.width, 1),
        &title,
        focused,
    );
    let inner = Rect::new(
        area.x,
        area.y + 1,
        area.width,
        area.height.saturating_sub(1),
    );
    if inner.height < 2 || inner.width < 8 {
        return;
    }

    let filter_area = Rect::new(inner.x, inner.y, inner.width, 1);
    let list_area = Rect::new(
        inner.x,
        inner.y + 1,
        inner.width,
        inner.height.saturating_sub(1),
    );
    hit_map.push_target(filter_area, HitTarget::ConnectFilterInput);
    hit_map.push_scroll_zone(list_area, ScrollZone::ConnectRight);
    render_registry_filter(frame, filter_area, connect);

    let agents = connect.filtered_registry();
    if agents.is_empty() {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                empty_registry_message(state, connect),
                Style::default().fg(text_faint_color()),
            )))
            .wrap(Wrap { trim: false }),
            list_area,
        );
        return;
    }
    render_registry_list(frame, list_area, state, connect, &agents, hit_map);
}

fn render_registry_filter(frame: &mut Frame<'_>, area: Rect, connect: &ConnectScreen) {
    let (background, label_color) = if connect.filtering {
        (row_focus_bg(), accent_color())
    } else {
        (surface_bg(), text_muted_color())
    };
    let query_width = area.width.saturating_sub(FILTER_LABEL_WIDTH) as usize;
    let mut spans = vec![Span::styled(
        t!(connect::FILTER_LABEL),
        Style::default()
            .fg(label_color)
            .bg(background)
            .add_modifier(Modifier::BOLD),
    )];
    spans.extend(connect.filter.render_spans(
        connect.filtering,
        t!(connect::FILTER_PLACEHOLDER).as_ref(),
        false,
        query_width,
        background,
    ));
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
    if connect.filtering {
        let cursor_x = area.x.saturating_add(
            FILTER_LABEL_WIDTH + connect.filter.cursor_visual_col(query_width) as u16,
        );
        if cursor_x < area.x.saturating_add(area.width) {
            frame.set_cursor_position((cursor_x, area.y));
        }
    }
}

fn empty_registry_message(state: &TuiState, connect: &ConnectScreen) -> String {
    let message = if matches!(
        state.pending_op_kind(),
        Some(PendingOpKind::SyncingRegistry)
    ) {
        t!(
            connect::SYNCING_REGISTRY_INDENTED,
            spin = spinner_frame(state)
        )
    } else if connect.registry_synced_at_ms.is_none() {
        t!(connect::REGISTRY_NOT_SYNCED)
    } else if connect.filter.is_empty() {
        t!(connect::REGISTRY_ALL_CONFIGURED)
    } else {
        t!(connect::REGISTRY_NO_MATCH, query = connect.filter.value())
    };
    message.into_owned()
}

fn render_registry_list(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    connect: &ConnectScreen,
    agents: &[&RegistryAgentCandidate],
    hit_map: &mut HitMap,
) {
    let highlights_selection = connect.active_pane == ConnectPane::Registry && !connect.filtering;
    let viewport_rows = area.height as usize;
    let row_area_width = area.width.saturating_sub(1);
    let scroll = if highlights_selection {
        scroll_to_selection(
            connect.right_scroll,
            connect.right_selected,
            agents.len(),
            viewport_rows,
        )
    } else {
        connect
            .right_scroll
            .min(agents.len().saturating_sub(viewport_rows))
    };
    let mut lines = Vec::with_capacity(viewport_rows);
    for (offset, agent) in agents.iter().skip(scroll).take(viewport_rows).enumerate() {
        let index = scroll + offset;
        let selected = highlights_selection && index == connect.right_selected;
        lines.push(registry_agent_row(agent, selected, row_area_width as usize));
        hit_map.push_target(
            Rect::new(area.x, area.y + offset as u16, row_area_width, 1),
            HitTarget::ConnectRegistryRow(index),
        );
    }
    frame.render_widget(
        Paragraph::new(lines),
        Rect::new(area.x, area.y, row_area_width, area.height),
    );
    if let Some(sb) = render_scrollbar(
        frame,
        area,
        agents.len(),
        viewport_rows,
        scroll,
        state.viewport.active_scrollbar_drag == Some(ScrollZone::ConnectRight),
    ) {
        hit_map.push_scrollbar(ScrollZone::ConnectRight, sb);
    }
}

fn registry_agent_row(
    agent: &RegistryAgentCandidate,
    selected: bool,
    width: usize,
) -> Line<'static> {
    let (badge, detail, color) = match &agent.resolution {
        RegistryResolution::LocalBinary { command, args } => (
            t!(connect::BADGE_PATH),
            format_cmd_line(command, args),
            ok_color(),
        ),
        RegistryResolution::PackageRunner {
            runner,
            runner_available,
            command,
            args,
            ..
        } => {
            let badge = match (runner.as_str(), *runner_available) {
                ("uvx", true) => t!(connect::BADGE_UVX),
                ("uvx", false) => t!(connect::BADGE_UVX_MISSING),
                (_, true) => t!(connect::BADGE_NPX),
                (_, false) => t!(connect::BADGE_NPX_MISSING),
            };
            (badge, format_cmd_line(command, args), warn_color())
        }
        RegistryResolution::Unavailable {
            expected_binary, ..
        } => {
            let install = expected_binary
                .as_deref()
                .map(|bin| t!(connect::INSTALL_BINARY, bin = bin).into_owned())
                .or_else(|| agent.website.clone())
                .unwrap_or_else(|| t!(connect::MANUAL_SETUP).into_owned());
            (t!(connect::BADGE_MANUAL), install, text_faint_color())
        }
    };
    full_row(
        selected,
        width,
        &format!("+ {} {badge}", agent.id),
        &format!("{} · {detail}", agent.name),
        color,
        text_muted_color(),
    )
}
