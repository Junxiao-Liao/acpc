use acpc_protocol::capabilities::{
    ModelSearchResult, SessionConfigChoice, SessionModel, filter_models,
};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use super::choice_list::{Choice, ChoiceList};
use crate::strings::tiers;
use crate::tui_app::background::PendingOpKind;
use crate::tui_app::overlay_state::ModelPickerState;
use crate::tui_app::render::pending_op_status;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    accent_style, row_focus_bg, text_faint_color, text_muted_style, warn_style,
};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, SEARCH_LABEL_WIDTH, ScrollZone, render_dock_chrome, search_input_width,
};

const COLUMN_GAP: usize = 2;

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
    let desired = (result.matches.len().clamp(3, 12) + 5) as u16;
    let hint = if picker.effort_options.is_empty() {
        t!(tiers::PICKER_HINT)
    } else {
        t!(tiers::PICKER_HINT_WITH_EFFORT)
    };
    let inner = render_dock_chrome(frame, area, desired, &picker.title, &hint, hit_map);
    if inner.height < 3 || inner.width < 16 {
        return;
    }
    let [search_area, effort_area, list_area] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(1),
    ])
    .areas(inner);
    hit_map.push_target(search_area, HitTarget::PickerSearchInput);
    hit_map.push_scroll_zone(list_area, ScrollZone::OverlayList);

    let loading = loading_status(state);
    render_search_row(frame, search_area, picker, &result);
    render_effort_row(frame, effort_area, picker, loading.as_deref(), hit_map);
    if !result.matches.is_empty() {
        model_list(state, picker, &result.matches).render(frame, list_area, hit_map);
    } else if loading.is_none() {
        let message = Span::styled(format!("  {}", empty_list_message(picker)), warn_style());
        frame.render_widget(
            Paragraph::new(message).wrap(Wrap { trim: false }),
            list_area,
        );
    }
}

fn loading_status(state: &TuiState) -> Option<String> {
    state
        .notifications
        .pending_op
        .as_ref()
        .filter(|op| matches!(op.kind, PendingOpKind::ProbingHarness(_)))
        .map(|op| pending_op_status(state, op))
}

fn render_search_row(
    frame: &mut Frame<'_>,
    area: Rect,
    picker: &ModelPickerState,
    result: &ModelSearchResult,
) {
    let row_style = Style::default().bg(row_focus_bg());
    let query_width = search_input_width(area.width);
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
    let count = if result.matches.len() < result.total_available {
        t!(
            tiers::PICKER_SHOWING,
            shown = result.matches.len(),
            total = result.total_available
        )
        .into_owned()
    } else {
        String::new()
    };
    let used = spans_width(&spans) + count.width();
    if used < area.width as usize {
        spans.push(Span::styled(
            " ".repeat(area.width as usize - used),
            row_style,
        ));
        spans.push(Span::styled(count, text_muted_style().bg(row_focus_bg())));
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

fn render_effort_row(
    frame: &mut Frame<'_>,
    area: Rect,
    picker: &ModelPickerState,
    loading: Option<&str>,
    hit_map: &mut HitMap,
) {
    let label = Span::styled(t!(tiers::PICKER_EFFORT_LABEL), text_muted_style());
    let line = if let Some(status) = loading {
        Line::from(Span::styled(format!(" {status}"), accent_style()))
    } else if picker.effort_options.is_empty() {
        let none = t!(tiers::PICKER_EFFORT_NOT_SUPPORTED);
        Line::from(vec![
            label,
            Span::styled(none, Style::default().fg(text_faint_color())),
        ])
    } else {
        hit_map.push_target(area, HitTarget::PickerEffort);
        let room = usize::from(area.width).saturating_sub(label.width());
        let choices = effort_choices(&picker.effort_options, picker.effort_selected, room);
        std::iter::once(label).chain(choices).collect()
    };
    frame.render_widget(Paragraph::new(line), area);
}

fn effort_choices(
    options: &[SessionConfigChoice],
    selected: usize,
    room: usize,
) -> Vec<Span<'static>> {
    let selected = selected.min(options.len().saturating_sub(1));
    let choices = options.iter().enumerate().map(|(index, option)| {
        if index == selected {
            Span::styled(
                format!("● {}", option.name),
                accent_style().add_modifier(Modifier::BOLD),
            )
        } else {
            Span::styled(option.name.clone(), text_muted_style())
        }
    });
    let gap = " ".repeat(COLUMN_GAP);
    let all = choices
        .clone()
        .flat_map(|choice| [Span::raw(gap.clone()), choice])
        .skip(1)
        .collect::<Vec<_>>();
    if spans_width(&all) <= room {
        return all;
    }
    choices.skip(selected).take(1).collect()
}

fn empty_list_message(picker: &ModelPickerState) -> String {
    if picker.query.is_empty() {
        t!(tiers::PICKER_NO_MODELS).into_owned()
    } else {
        t!(tiers::PICKER_NO_MATCH, query = picker.query.value().trim()).into_owned()
    }
}

fn model_list(state: &TuiState, picker: &ModelPickerState, models: &[SessionModel]) -> ChoiceList {
    let current = picker.current_model.as_deref().unwrap_or_default();
    ChoiceList {
        choices: models
            .iter()
            .map(|model| Choice {
                name: model.name.clone(),
                detail: model_detail(model),
                is_current: model.id == current,
            })
            .collect(),
        selected: picker.selected,
        scroll: picker.scroll,
        scrollbar_dragging: state.viewport.active_scrollbar_drag == Some(ScrollZone::OverlayList),
    }
}

fn model_detail(model: &SessionModel) -> String {
    Some(&model.id)
        .filter(|id| **id != model.name)
        .into_iter()
        .chain(&model.description)
        .filter(|part| !part.is_empty())
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(" · ")
}
