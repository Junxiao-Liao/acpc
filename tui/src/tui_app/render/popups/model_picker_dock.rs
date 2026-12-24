use acpc_protocol::capabilities::{ModelSearchResult, SessionModel, filter_models};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use crate::strings::{app, tiers};
use crate::tui_app::background::PendingOpKind;
use crate::tui_app::overlay_state::{ModelPickerState, ModelPickerTarget};
use crate::tui_app::render::spinner_frame;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    accent_color, accent_style, ok_color, row_focus_bg, text_faint_color, text_muted_color,
    text_muted_style, warn_style,
};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, ScrollZone, button_span, full_row, render_dock_chrome, render_scrollbar,
    scroll_to_selection,
};

const SEARCH_LABEL_WIDTH: u16 = 9;
const SEARCH_RESERVED_WIDTH: u16 = 18;

pub(super) fn render_model_picker_dock(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    picker: &ModelPickerState,
    hit_map: &mut HitMap,
) {
    let result = filter_models(
        &picker.models,
        picker.current_model.as_deref(),
        picker.query.value(),
    );
    let desired = (result.matches.len().clamp(3, 12) + 6) as u16;
    let inner = render_dock_chrome(
        frame,
        area,
        desired,
        &picker.title,
        t!(tiers::PICKER_ESC_CLOSE).as_ref(),
        hit_map,
    );
    if inner.height < 4 || inner.width < 16 {
        return;
    }
    let [search_area, effort_area, list_area, footer_area] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(2),
        Constraint::Length(1),
    ])
    .areas(inner);
    hit_map.push_target(search_area, HitTarget::PickerSearchInput);
    hit_map.push_scroll_zone(list_area, ScrollZone::OverlayList);

    let loading_label = loading_label(state, picker);
    render_search_row(frame, search_area, picker, &result);
    render_effort_row(frame, effort_area, picker, hit_map);
    if result.matches.is_empty() {
        let message = empty_list_message(picker, loading_label.as_deref());
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(message, warn_style())))
                .wrap(Wrap { trim: false }),
            list_area,
        );
    } else {
        let scrollbar_dragging =
            state.viewport.active_scrollbar_drag == Some(ScrollZone::OverlayList);
        render_model_list(
            frame,
            list_area,
            picker,
            &result.matches,
            scrollbar_dragging,
            hit_map,
        );
    }
    let hint = loading_label.map_or_else(
        || footer_hint_span(picker),
        |label| {
            Span::styled(
                format!(" {label} "),
                accent_style().add_modifier(Modifier::BOLD),
            )
        },
    );
    render_footer(frame, footer_area, state, hint, hit_map);
}

fn loading_label(state: &TuiState, picker: &ModelPickerState) -> Option<String> {
    match state.pending_op_kind() {
        Some(PendingOpKind::ProbingHarness(label)) => {
            Some(t!(tiers::PROBING_HARNESS, id = label).into_owned())
        }
        _ if picker.loading => {
            Some(t!(tiers::PICKER_LOADING_MODELS, spin = spinner_frame(state)).into_owned())
        }
        _ => None,
    }
}

fn render_search_row(
    frame: &mut Frame<'_>,
    area: Rect,
    picker: &ModelPickerState,
    result: &ModelSearchResult,
) {
    let row_style = Style::default().bg(row_focus_bg());
    let query_width = area.width.saturating_sub(SEARCH_RESERVED_WIDTH) as usize;
    let mut spans = vec![Span::styled(
        t!(tiers::PICKER_SEARCH_LABEL),
        accent_style()
            .bg(row_focus_bg())
            .add_modifier(Modifier::BOLD),
    )];
    spans.extend(picker.query.render_spans(
        true,
        t!(tiers::PICKER_SEARCH_PLACEHOLDER).as_ref(),
        false,
        query_width,
        row_focus_bg(),
    ));
    let count_badge = if result.matches.len() < result.total_available {
        t!(
            tiers::PICKER_SHOWING,
            shown = result.matches.len(),
            total = result.total_available
        )
    } else {
        t!(tiers::PICKER_TOTAL, total = result.total_available)
    };
    let used = spans_width(&spans) + count_badge.width();
    if used < area.width as usize {
        spans.push(Span::styled(
            " ".repeat(area.width as usize - used),
            row_style,
        ));
        spans.push(Span::styled(
            count_badge.into_owned(),
            text_muted_style().bg(row_focus_bg()),
        ));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
    let cursor_x = area
        .x
        .saturating_add(SEARCH_LABEL_WIDTH + picker.query.cursor_visual_col(query_width) as u16);
    if cursor_x < area.x.saturating_add(area.width) {
        frame.set_cursor_position((cursor_x, area.y));
    }
}

fn spans_width(spans: &[Span<'_>]) -> usize {
    spans.iter().map(|span| span.content.as_ref().width()).sum()
}

fn saves_harness_default(picker: &ModelPickerState) -> bool {
    matches!(picker.target, ModelPickerTarget::HarnessDefault { .. })
}

fn render_effort_row(
    frame: &mut Frame<'_>,
    area: Rect,
    picker: &ModelPickerState,
    hit_map: &mut HitMap,
) {
    let faint = Style::default().fg(text_faint_color());
    let Some(last_option) = picker.effort_options.len().checked_sub(1) else {
        let message = if picker.loading {
            t!(tiers::PICKER_LOADING_EFFORT)
        } else {
            t!(tiers::PICKER_EFFORT_NOT_SUPPORTED)
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(message, faint))),
            area,
        );
        return;
    };
    hit_map.push_target(area, HitTarget::PickerAction("effort"));
    let selected_name = picker
        .effort_options
        .get(picker.effort_selected.min(last_option))
        .map_or_default(|choice| choice.name.clone());
    let hint = if saves_harness_default(picker) {
        t!(tiers::PICKER_EFFORT_HINT_SAVE)
    } else {
        t!(tiers::PICKER_EFFORT_HINT)
    };
    let selected_style = accent_style().add_modifier(Modifier::BOLD);
    let spans = vec![
        Span::styled(t!(tiers::PICKER_EFFORT_LABEL), text_muted_style()),
        Span::styled("● ", selected_style),
        Span::styled(selected_name, selected_style),
        Span::styled(hint, faint),
    ];
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn empty_list_message(picker: &ModelPickerState, loading_label: Option<&str>) -> String {
    if let Some(label) = loading_label {
        return format!("  {label}");
    }
    let query = picker.query.value().trim();
    if !picker.models.is_empty() {
        t!(tiers::PICKER_NO_MATCH, query = query).into_owned()
    } else if picker.query.is_empty() {
        t!(tiers::PICKER_NO_MODELS).into_owned()
    } else {
        t!(tiers::PICKER_USE_CUSTOM, id = query).into_owned()
    }
}

fn render_model_list(
    frame: &mut Frame<'_>,
    area: Rect,
    picker: &ModelPickerState,
    models: &[SessionModel],
    scrollbar_dragging: bool,
    hit_map: &mut HitMap,
) {
    let viewport_rows = area.height as usize;
    let row_area_width = area.width.saturating_sub(1);
    let scroll = scroll_to_selection(picker.scroll, picker.selected, models.len(), viewport_rows);
    let mut lines = Vec::with_capacity(viewport_rows);
    for (offset, model) in models.iter().skip(scroll).take(viewport_rows).enumerate() {
        let index = scroll + offset;
        lines.push(model_row(
            picker,
            model,
            index == picker.selected,
            row_area_width as usize,
        ));
        hit_map.push_target(
            Rect::new(area.x, area.y + offset as u16, row_area_width, 1),
            HitTarget::PickerRow(index),
        );
    }
    frame.render_widget(
        Paragraph::new(lines),
        Rect::new(area.x, area.y, row_area_width, area.height),
    );
    if let Some(scrollbar) = render_scrollbar(
        frame,
        area,
        models.len(),
        viewport_rows,
        scroll,
        scrollbar_dragging,
    ) {
        hit_map.push_scrollbar(ScrollZone::OverlayList, scrollbar);
    }
}

fn model_row(
    picker: &ModelPickerState,
    model: &SessionModel,
    selected: bool,
    width: usize,
) -> Line<'static> {
    let is_current = picker.current_model.as_deref() == Some(model.id.as_str());
    let (left, left_color) = if is_current {
        (format!("★ {}", model.name), ok_color())
    } else {
        (model.name.clone(), text_muted_color())
    };
    let right = match &model.description {
        Some(description) if !description.is_empty() => format!("{} · {description}", model.id),
        _ => model.id.clone(),
    };
    full_row(
        selected,
        width,
        &left,
        &right,
        left_color,
        text_muted_color(),
    )
}

fn footer_hint_span(picker: &ModelPickerState) -> Span<'static> {
    let hint = if saves_harness_default(picker) {
        t!(tiers::PICKER_FOOTER_SAVE)
    } else {
        t!(tiers::PICKER_FOOTER_SELECT)
    };
    Span::styled(hint, text_muted_style())
}

fn render_footer(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    hint: Span<'static>,
    hit_map: &mut HitMap,
) {
    let probing = matches!(
        state.pending_op_kind(),
        Some(PendingOpKind::ProbingHarness(_))
    );
    let probe_label = if probing {
        t!(app::PROBING, spin = spinner_frame(state))
    } else {
        t!(app::PROBE)
    };
    let probe_button = button_span(probe_label.as_ref(), false, accent_color());
    let button_width = probe_button.content.as_ref().width() as u16;
    let button_x = area.x + area.width.saturating_sub(button_width + 1);
    let hint_end = area.x as usize + hint.content.as_ref().width();
    let mut spans = vec![hint];
    if hint_end + 2 < button_x as usize {
        spans.push(Span::raw(" ".repeat(button_x as usize - hint_end)));
        spans.push(probe_button);
        hit_map.push_target(
            Rect::new(button_x, area.y, button_width, 1),
            HitTarget::PickerAction("probe"),
        );
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}
