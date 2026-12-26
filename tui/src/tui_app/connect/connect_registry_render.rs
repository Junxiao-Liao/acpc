use acpc_core::{RegistryAgentCandidate, RegistryResolution};
use ratatui::Frame;
use ratatui::layout::{Margin, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use super::connect_render::render_pane_header;
use crate::strings::connect;
use crate::tui_app::connect_state::{ConnectPane, ConnectScreen};
use crate::tui_app::render::{pad_width, truncate_width};
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    accent_color, ok_color, row_focus_bg, surface_bg, text_color, text_faint_color,
    text_muted_color,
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

    if connect.loading {
        return;
    }
    if connect.registry_agents.is_empty() {
        let message = if connect.registry_synced_at_ms.is_none() {
            t!(connect::REGISTRY_NOT_SYNCED)
        } else {
            t!(connect::REGISTRY_EMPTY)
        };
        render_note(frame, inner, &message);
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
        let message = t!(connect::REGISTRY_NO_MATCH, query = connect.filter.value());
        render_note(frame, list_area, &message);
        return;
    }
    render_registry_list(frame, list_area, state, connect, &agents, hit_map);
}

fn render_note(frame: &mut Frame<'_>, area: Rect, text: &str) {
    let note = Paragraph::new(Span::styled(
        text.to_owned(),
        Style::default().fg(text_faint_color()),
    ));
    frame.render_widget(
        note.wrap(Wrap { trim: false }),
        area.inner(Margin::new(2, 0)),
    );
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
        lines.push(registry_agent_row(
            connect,
            agent,
            selected,
            row_area_width as usize,
        ));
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
    connect: &ConnectScreen,
    agent: &RegistryAgentCandidate,
    selected: bool,
    width: usize,
) -> Line<'static> {
    let (state, color) = if connect.is_configured(&agent.id) {
        (t!(connect::AGENT_CONFIGURED), text_faint_color())
    } else {
        match &agent.resolution {
            RegistryResolution::LocalBinary { .. } => (t!(connect::AGENT_INSTALLED), ok_color()),
            RegistryResolution::PackageRunner {
                runner,
                runner_available: true,
                ..
            } => (t!(connect::AGENT_RUNS_WITH, runner = runner), text_color()),
            RegistryResolution::PackageRunner { runner, .. } => (
                t!(connect::AGENT_NEEDS_RUNNER, runner = runner),
                text_muted_color(),
            ),
            RegistryResolution::Unavailable { .. } => {
                (t!(connect::AGENT_NOT_INSTALLED), text_muted_color())
            }
        }
    };
    let name = Some(agent.name.as_str()).filter(|name| *name != agent.id);
    let detail = std::iter::once(state.as_ref())
        .chain(name)
        .collect::<Vec<_>>()
        .join(" · ");
    let names_width = connect
        .registry_agents
        .iter()
        .map(|agent| agent.id.width())
        .max()
        .unwrap_or_default()
        .min(width * 3 / 5);
    full_row(
        selected,
        width,
        &pad_width(&agent.id, names_width),
        &truncate_width(
            &detail,
            width.saturating_sub(names_width.max(agent.id.width()) + 4),
        ),
        color,
        text_muted_color(),
    )
}
