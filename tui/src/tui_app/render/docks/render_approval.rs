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
    rows + 3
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
    let content_area = Rect::new(
        area.x,
        area.y + 1,
        area.width,
        area.height.saturating_sub(2),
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

    let choices = approval_choices(card);
    let selected = interaction
        .selected
        .map(|index| index.min(choices.len().saturating_sub(1)));
    let mut button_spans = vec![Span::raw(" ")];
    let mut col = area.x + 1;
    let btn_y = area.bottom().saturating_sub(1);
    for (idx, (key, label)) in choices.iter().enumerate() {
        let style = if selected == Some(idx) {
            filled_style(accent_color())
        } else {
            text_muted_style()
        };
        let text = if selected.is_none() && *key == "Esc" {
            format!(" {label} ")
        } else {
            format!(" [{key}] {label} ")
        };
        let w = text.width() as u16;
        hit_map.push_target(Rect::new(col, btn_y, w, 1), HitTarget::ApprovalChoice(idx));
        button_spans.push(Span::styled(text, style));
        button_spans.push(Span::raw(" "));
        col = col.saturating_add(w + 1);
    }
    frame.render_widget(
        Paragraph::new(Line::from(button_spans)),
        Rect::new(area.x, btn_y, area.width, 1),
    );
    preserve_inner_spaces(frame, area);
}

pub(crate) fn approval_choices(
    card: &PermissionCard,
) -> Vec<(&'static str, std::borrow::Cow<'static, str>)> {
    let mut list = Vec::new();
    if card.can_approve {
        list.push(("y", t!(app::APPROVAL_ALLOW_ONCE)));
    }
    if card.can_always_this_session {
        list.push(("a", t!(app::APPROVAL_ALWAYS)));
    }
    if card.can_deny {
        list.push(("n", t!(app::APPROVAL_DENY)));
    }
    list.push(("Esc", t!(app::CANCEL)));
    list
}
