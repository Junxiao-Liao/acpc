use acpc_protocol::approvals::PermissionCard;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::markdown::wrap_source_plain;
use crate::tui_app::render::render_hairline;
use crate::tui_app::text_sanitize::sanitize_single_line;
use crate::tui_app::theme::{
    accent_color, filled_style, text_muted_style, text_strong_style, warn_color, warn_style,
};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, ScrollZone, preserve_inner_spaces, render_scrollbar,
};

pub(crate) fn approval_height_for(width: u16, card: &PermissionCard) -> u16 {
    let clean = sanitize_single_line(&card.title);
    let rows = wrap_source_plain(&clean, width.saturating_sub(2).max(8) as usize)
        .len()
        .clamp(1, 3) as u16;
    rows + 2 + choice_rows(card, width)
}

#[derive(Clone, Copy)]
pub(crate) struct ApprovalRenderState {
    pub selected: Option<usize>,
    pub in_grace: bool,
    pub scroll: usize,
    pub scrollbar_dragging: bool,
}

pub(crate) fn render_approval_card(
    frame: &mut Frame<'_>,
    area: Rect,
    card: &PermissionCard,
    actor_label: Option<&str>,
    interaction: ApprovalRenderState,
    hit_map: &mut HitMap,
) {
    if area.height < 4 || area.width < 4 {
        return;
    }
    render_hairline(
        frame,
        Rect::new(area.x, area.y, area.width, 1),
        warn_color(),
    );
    let lead_fallback = t!(app::LEAD_LABEL);
    let origin = card.origin.as_deref().unwrap_or(lead_fallback.as_ref());
    let origin_with_actor = match actor_label.filter(|a| !a.is_empty()) {
        Some(actor) => format!("{origin} · {actor}"),
        None => origin.to_owned(),
    };
    let header = if interaction.in_grace {
        t!(app::APPROVAL_NEEDED_WAITING, origin = origin_with_actor).into_owned()
    } else {
        t!(app::APPROVAL_NEEDED, origin = origin_with_actor).into_owned()
    };
    let content_width = area.width.saturating_sub(2).max(8) as usize;
    let mut content_rows = Vec::new();
    for row in wrap_source_plain(&header, content_width) {
        content_rows.push(Line::from(Span::styled(
            row,
            warn_style().add_modifier(Modifier::BOLD),
        )));
    }
    let clean_title = sanitize_single_line(&card.title);
    for row in wrap_source_plain(&clean_title, content_width) {
        content_rows.push(Line::from(Span::styled(
            format!(" {row}"),
            text_strong_style(),
        )));
    }
    if content_rows.is_empty() {
        content_rows.push(Line::raw(""));
    }
    let button_rows = choice_rows(card, area.width).min(area.height.saturating_sub(2));
    let buttons_top = area.bottom().saturating_sub(button_rows);
    let content_area = Rect::new(
        area.x,
        area.y + 1,
        area.width,
        area.height.saturating_sub(1 + button_rows),
    );
    let view_h = content_area.height as usize;
    let total_rows = content_rows.len();
    let max_scroll = total_rows.saturating_sub(view_h);
    let scroll = interaction.scroll.min(max_scroll);
    let visible: Vec<Line<'static>> = content_rows.into_iter().skip(scroll).take(view_h).collect();
    frame.render_widget(Paragraph::new(visible), content_area);
    hit_map.push_scroll_zone(area, ScrollZone::Approval);
    if let Some(sb) = render_scrollbar(
        frame,
        content_area,
        total_rows,
        view_h,
        scroll,
        interaction.scrollbar_dragging,
    ) {
        hit_map.push_scrollbar(ScrollZone::Approval, sb);
    }

    let choices = choice_texts(card, interaction.selected.is_some());
    let selected = interaction
        .selected
        .map(|index| index.min(choices.len().saturating_sub(1)));
    let buttons = choice_buttons(&choices, area.width);
    for (idx, (button, text)) in buttons.into_iter().zip(choices).enumerate() {
        let style = if selected == Some(idx) {
            filled_style(accent_color())
        } else {
            text_muted_style()
        };
        let place = Rect::new(
            area.x + button.x,
            buttons_top + button.y,
            button.width,
            button.height,
        );
        frame.render_widget(Paragraph::new(Span::styled(text, style)), place);
        hit_map.push_target(place, HitTarget::ApprovalChoice(idx));
    }
    preserve_inner_spaces(frame, area);
}

fn choice_texts(card: &PermissionCard, esc_cancels: bool) -> Vec<String> {
    approval_choices(card)
        .into_iter()
        .map(|(key, label)| {
            if key == "Esc" && !esc_cancels {
                format!(" {label} ")
            } else {
                format!(" [{key}] {label} ")
            }
        })
        .collect()
}

fn choice_buttons(texts: &[String], width: u16) -> Vec<Rect> {
    let mut place = Rect::new(1, 0, 0, 1);
    texts
        .iter()
        .map(|text| {
            let wanted = text.width() as u16;
            if place.x > 1 && place.x + wanted > width {
                place.x = 1;
                place.y += 1;
            }
            let button = Rect {
                width: wanted.min(width.saturating_sub(place.x)),
                ..place
            };
            place.x += wanted + 1;
            button
        })
        .collect()
}

fn choice_rows(card: &PermissionCard, width: u16) -> u16 {
    choice_buttons(&choice_texts(card, true), width)
        .last()
        .map_or(1, |button| button.y + 1)
}

pub(crate) fn approval_choices(
    card: &PermissionCard,
) -> Vec<(&'static str, std::borrow::Cow<'static, str>)> {
    let mut list = Vec::new();
    if card.can_approve {
        list.push(("y", t!(app::APPROVAL_ALLOW_ONCE)));
    }
    if card.can_always_this_session {
        let label = if card.web_for_research {
            app::APPROVAL_WEB_FOR_RESEARCH
        } else {
            app::APPROVAL_ALWAYS
        };
        list.push(("a", t!(label)));
    }
    if card.can_deny {
        list.push(("n", t!(app::APPROVAL_DENY)));
    }
    list.push(("Esc", t!(app::CANCEL)));
    list
}
