use acpc_core::RegistryResolution;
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
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    SPINNER, accent_color, ok_color, row_focus_bg, surface_bg, text_faint_color, text_muted_color,
    warn_color,
};
use crate::tui_app::ui_chrome::{HitMap, HitTarget, ScrollZone, full_row, render_scrollbar};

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

    let filter_bg = if connect.filtering {
        row_focus_bg()
    } else {
        surface_bg()
    };
    let mut filter_spans = vec![Span::styled(
        t!(connect::FILTER_LABEL),
        Style::default()
            .fg(if connect.filtering {
                accent_color()
            } else {
                text_muted_color()
            })
            .bg(filter_bg)
            .add_modifier(Modifier::BOLD),
    )];
    filter_spans.extend(connect.filter.render_spans(
        connect.filtering,
        t!(connect::FILTER_PLACEHOLDER).as_ref(),
        false,
        inner.width.saturating_sub(13) as usize,
        filter_bg,
    ));
    frame.render_widget(Paragraph::new(Line::from(filter_spans)), filter_area);
    if connect.filtering {
        let cursor_x = filter_area.x.saturating_add(
            13 + connect
                .filter
                .cursor_visual_col(filter_area.width.saturating_sub(13) as usize)
                as u16,
        );
        if cursor_x < filter_area.x.saturating_add(filter_area.width) {
            frame.set_cursor_position((cursor_x, filter_area.y));
        }
    }

    let reg_list = connect.filtered_registry();
    if reg_list.is_empty() {
        let msg = if matches!(
            state.pending_op_kind(),
            Some(PendingOpKind::SyncingRegistry)
        ) {
            let spin = SPINNER[(state.viewport.tick as usize) % SPINNER.len()];
            t!(connect::SYNCING_REGISTRY_INDENTED, spin = spin).into_owned()
        } else if connect.registry_synced_at_ms.is_none() {
            t!(connect::REGISTRY_NOT_SYNCED).into_owned()
        } else if connect.filter.is_empty() {
            t!(connect::REGISTRY_ALL_CONFIGURED).into_owned()
        } else {
            t!(connect::REGISTRY_NO_MATCH, query = connect.filter.value()).into_owned()
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                msg,
                Style::default().fg(text_faint_color()),
            )))
            .wrap(Wrap { trim: false }),
            list_area,
        );
        return;
    }

    let view_h = list_area.height as usize;
    let content_w = list_area.width.saturating_sub(1) as usize;
    let max_scroll = reg_list.len().saturating_sub(view_h);
    let mut scroll = connect.right_scroll.min(max_scroll);
    if focused && !connect.filtering {
        if connect.right_selected < scroll {
            scroll = connect.right_selected;
        } else if view_h > 0 && connect.right_selected >= scroll + view_h {
            scroll = (connect.right_selected + 1)
                .saturating_sub(view_h)
                .min(max_scroll);
        }
    }
    let mut lines = Vec::with_capacity(view_h);
    for (offset, agent) in reg_list.iter().skip(scroll).take(view_h).enumerate() {
        let abs_idx = scroll + offset;
        let selected = focused && !connect.filtering && abs_idx == connect.right_selected;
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
                let tag = match (runner.as_str(), *runner_available) {
                    ("uvx", true) => t!(connect::BADGE_UVX),
                    ("uvx", false) => t!(connect::BADGE_UVX_MISSING),
                    (_, true) => t!(connect::BADGE_NPX),
                    (_, false) => t!(connect::BADGE_NPX_MISSING),
                };
                (tag, format_cmd_line(command, args), warn_color())
            }
            RegistryResolution::Unavailable {
                expected_binary, ..
            } => {
                let info = expected_binary
                    .as_deref()
                    .map(|bin| t!(connect::INSTALL_BINARY, bin = bin).into_owned())
                    .or_else(|| agent.website.clone())
                    .unwrap_or_else(|| t!(connect::MANUAL_SETUP).into_owned());
                (t!(connect::BADGE_MANUAL), info, text_faint_color())
            }
        };
        lines.push(full_row(
            selected,
            content_w,
            &format!("+ {} {badge}", agent.id),
            &format!("{} · {detail}", agent.name),
            color,
            text_muted_color(),
        ));
        hit_map.push_target(
            Rect::new(
                list_area.x,
                list_area.y + offset as u16,
                list_area.width.saturating_sub(1),
                1,
            ),
            HitTarget::ConnectRegistryRow(abs_idx),
        );
    }
    frame.render_widget(
        Paragraph::new(lines),
        Rect::new(
            list_area.x,
            list_area.y,
            list_area.width.saturating_sub(1),
            list_area.height,
        ),
    );
    if let Some(sb) = render_scrollbar(
        frame,
        list_area,
        reg_list.len(),
        view_h,
        scroll,
        state.viewport.active_scrollbar_drag == Some(ScrollZone::ConnectRight),
    ) {
        hit_map.push_scrollbar(ScrollZone::ConnectRight, sb);
    }
}
