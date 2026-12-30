pub(crate) use super::chrome_layout::{
    compose_lr_line, preserve_inner_spaces, scroll_to_selection, styled_field_row,
};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};
use unicode_width::UnicodeWidthStr;

use crate::tui_app::markdown::wrap_name;
use crate::tui_app::state::ToastKind;
pub(super) use crate::tui_app::theme::{
    CRUMB_SEP, DIVIDER_ACTIVE, DIVIDER_IDLE, EMPTY_GUTTER, FOCUS_GUTTER, HAIRLINE, SCROLL_THUMB,
    SCROLL_TRACK, accent_color, accent_style, border_color, border_focus_color, canvas_bg,
    notice_style, row_focus_bg, scroll_thumb_color, scroll_track_color, surface_bg,
    text_faint_color, text_muted_color, text_muted_style, title_style,
};
use crate::tui_app::theme::{err_color, filled_style, ok_color, tool_color};

pub(crate) use crate::tui_app::hit_targets::{
    DividerId, DividerMetrics, HitMap, HitTarget, ScrollZone, ScrollbarMetrics,
};

pub(crate) fn render_scrollbar(
    frame: &mut Frame<'_>,
    area: Rect,
    total_items: usize,
    viewport_items: usize,
    offset: usize,
    dragging: bool,
) -> Option<ScrollbarMetrics> {
    if total_items <= viewport_items || area.width == 0 || area.height == 0 {
        return None;
    }
    let x = area.x + area.width - 1;
    let track_rect = Rect::new(x, area.y, 1, area.height);
    let max_offset = total_items.saturating_sub(viewport_items);
    let track_h = area.height as usize;
    let proportional =
        ((track_h as u128 * viewport_items as u128) / total_items.max(1) as u128) as usize;
    let thumb_height = proportional.clamp(1, track_h) as u16;
    let travel = area.height.saturating_sub(thumb_height);
    let clamped = offset.min(max_offset);
    let thumb_offset = ((travel as u128 * clamped as u128) / max_offset.max(1) as u128) as u16;
    let thumb_top = area.y + thumb_offset;
    let thumb_color = if dragging {
        accent_color()
    } else {
        scroll_thumb_color()
    };
    let buf = frame.buffer_mut();
    for row in 0..area.height {
        buf.set_string(
            x,
            area.y + row,
            SCROLL_TRACK,
            Style::default().fg(scroll_track_color()),
        );
    }
    for row in 0..thumb_height {
        buf.set_string(
            x,
            thumb_top + row,
            SCROLL_THUMB,
            Style::default().fg(thumb_color),
        );
    }
    Some(ScrollbarMetrics {
        track_rect,
        thumb_top,
        thumb_height,
        max_offset,
        viewport_items,
        offset: clamped,
    })
}

pub(crate) fn render_divider(frame: &mut Frame<'_>, rect: Rect, active: bool) {
    let glyph = if active { DIVIDER_ACTIVE } else { DIVIDER_IDLE };
    let color = if active {
        accent_color()
    } else {
        border_color()
    };
    let buf = frame.buffer_mut();
    for row in 0..rect.height {
        buf.set_string(rect.x, rect.y + row, glyph, Style::default().fg(color));
    }
}

type KeyHint<'a, L> = (&'a str, L, Option<HitTarget>);

pub(crate) fn render_screen_chrome<L: AsRef<str>>(
    frame: &mut Frame<'_>,
    area: Rect,
    breadcrumbs: &[&str],
    right_spans: Vec<Span<'static>>,
    key_hints: &[KeyHint<'_, L>],
    hit_map: &mut HitMap,
) -> Rect {
    frame.render_widget(Clear, area);
    frame.render_widget(
        Block::default().style(Style::default().bg(canvas_bg())),
        area,
    );
    if area.height < 4 || area.width < 12 {
        return area;
    }

    let mut left_spans = vec![Span::raw(" ")];
    for (idx, crumb) in breadcrumbs.iter().enumerate() {
        if idx > 0 {
            left_spans.push(Span::styled(
                CRUMB_SEP,
                Style::default().fg(text_faint_color()),
            ));
        }
        let is_last = idx + 1 == breadcrumbs.len();
        left_spans.push(Span::styled(
            (*crumb).to_owned(),
            if is_last {
                title_style()
            } else if idx == 0 {
                accent_style().add_modifier(Modifier::BOLD)
            } else {
                text_muted_style()
            },
        ));
    }
    let title_line = compose_lr_line(left_spans, right_spans, area.width as usize);
    finish_screen_chrome(frame, area, title_line, key_hints, hit_map)
}

pub(crate) fn render_tabbed_screen_chrome<L: AsRef<str>, T: Clone + PartialEq>(
    frame: &mut Frame<'_>,
    area: Rect,
    tabs: &[(T, std::borrow::Cow<'_, str>, HitTarget)],
    active_tab: &T,
    right_spans: Vec<Span<'static>>,
    key_hints: &[KeyHint<'_, L>],
    hit_map: &mut HitMap,
) -> Rect {
    frame.render_widget(Clear, area);
    frame.render_widget(
        Block::default().style(Style::default().bg(canvas_bg())),
        area,
    );
    if area.height < 4 || area.width < 12 {
        return area;
    }

    let mut left_spans = vec![
        Span::raw(" "),
        Span::styled("acpc", accent_style().add_modifier(Modifier::BOLD)),
        Span::styled(CRUMB_SEP, Style::default().fg(text_faint_color())),
    ];
    let mut column = area.x + 1 + 4 + CRUMB_SEP.width() as u16;
    for (idx, (tab, label, target)) in tabs.iter().enumerate() {
        if idx > 0 {
            left_spans.push(Span::raw(" "));
            column += 1;
        }
        let text = format!(" {} ", label.as_ref());
        let width = text.width() as u16;
        let style = if tab == active_tab {
            filled_style(accent_color())
        } else {
            text_muted_style()
        };
        hit_map.push_target(
            Rect::new(column, area.y, width, 1).intersection(area),
            target.clone(),
        );
        column += width;
        left_spans.push(Span::styled(text, style));
    }
    let title_line = compose_lr_line(left_spans, right_spans, area.width as usize);
    finish_screen_chrome(frame, area, title_line, key_hints, hit_map)
}

fn finish_screen_chrome<L: AsRef<str>>(
    frame: &mut Frame<'_>,
    area: Rect,
    title_line: Line<'static>,
    key_hints: &[KeyHint<'_, L>],
    hit_map: &mut HitMap,
) -> Rect {
    frame.render_widget(
        Paragraph::new(title_line),
        Rect::new(area.x, area.y, area.width, 1),
    );

    let rule = HAIRLINE.repeat(area.width as usize);
    frame.render_widget(
        Paragraph::new(Span::styled(
            rule.clone(),
            Style::default().fg(border_color()),
        )),
        Rect::new(area.x, area.y + 1, area.width, 1),
    );
    let hint_rows = wrap_key_hints(key_hints, area.width.into());
    let hint_height = (hint_rows.len() as u16).min(area.height - 3);
    let [_, body, bottom_rule, footer] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Fill(1),
        Constraint::Length(1),
        Constraint::Length(hint_height),
    ])
    .areas(area);
    frame.render_widget(
        Paragraph::new(Span::styled(rule, Style::default().fg(border_color()))),
        bottom_rule,
    );
    for (row, hints) in footer.rows().zip(&hint_rows) {
        render_key_hints(frame, row, hints, hit_map);
    }
    body
}

pub(crate) fn render_dock_chrome(
    frame: &mut Frame<'_>,
    area: Rect,
    desired_height: u16,
    title: &str,
    right_hint: &str,
    hit_map: &mut HitMap,
) -> Rect {
    let title_width = title.width() + 1;
    let hint_is_beside_title = title_width + right_hint.width() + 3 < usize::from(area.width);
    let hint_rows = if hint_is_beside_title {
        Vec::new()
    } else {
        wrap_name(right_hint, usize::from(area.width).saturating_sub(2))
    };
    let hint_height = hint_rows.len() as u16;
    let max_h = ((area.height as u32 * 58) / 100).max(8) as u16;
    let height = desired_height
        .saturating_add(1 + hint_height)
        .clamp(6, max_h)
        .min(area.height);
    let dock = Rect::new(
        area.x,
        area.y.saturating_add(area.height.saturating_sub(height)),
        area.width,
        height,
    );
    frame.render_widget(Clear, dock);
    hit_map.mask_rect(dock);
    frame.render_widget(
        Block::default().style(Style::default().bg(surface_bg())),
        dock,
    );
    frame.render_widget(
        Paragraph::new(Span::styled(
            HAIRLINE.repeat(dock.width as usize),
            Style::default().fg(border_focus_color()).bg(surface_bg()),
        )),
        Rect::new(dock.x, dock.y, dock.width, 1),
    );
    let title_row = Rect::new(dock.x, dock.y + 1, dock.width, 1);
    frame.render_widget(
        Paragraph::new(Span::styled(format!(" {title}"), title_style())),
        title_row,
    );
    if hint_is_beside_title {
        let column = dock.right().saturating_sub(right_hint.width() as u16 + 1);
        render_dock_hint(frame, column, title_row.y, right_hint, hit_map);
    }
    for (row, hint) in (title_row.y + 1..dock.bottom()).zip(&hint_rows) {
        render_dock_hint(frame, dock.x + 1, row, hint.trim_end(), hit_map);
    }
    let bottom_rule = Rect::new(dock.x, dock.bottom() - 1, dock.width, 1);
    frame.render_widget(
        Paragraph::new(Span::styled(
            HAIRLINE.repeat(dock.width as usize),
            Style::default().fg(border_color()).bg(surface_bg()),
        )),
        bottom_rule,
    );
    Rect::new(
        dock.x,
        dock.y + 2 + hint_height,
        dock.width,
        dock.height.saturating_sub(3 + hint_height),
    )
}

fn render_dock_hint(
    frame: &mut Frame<'_>,
    column: u16,
    row: u16,
    hint: &str,
    hit_map: &mut HitMap,
) {
    let area = Rect::new(column, row, hint.width() as u16, 1).intersection(frame.area());
    frame.render_widget(Span::styled(hint.to_owned(), notice_style()), area);
    if let Some((before, from_escape)) = hint
        .find("Esc")
        .map(|start| (hint[..start].width(), &hint[start..]))
    {
        let label = from_escape.split('·').next().unwrap_or("Esc").trim_end();
        let label_area = Rect::new(column + before as u16, row, label.width() as u16, 1);
        hit_map.push_target(label_area, HitTarget::CloseOverlay);
    }
}

const BETWEEN_KEY_HINTS: &str = " · ";

fn key_hint_width<L: AsRef<str>>((key, label, _): &KeyHint<'_, L>) -> usize {
    key.width() + 1 + label.as_ref().width()
}

fn wrap_key_hints<'a, 'b, L: AsRef<str>>(
    hints: &'a [KeyHint<'b, L>],
    width: usize,
) -> Vec<Vec<&'a KeyHint<'b, L>>> {
    let (rows, _) = hints.iter().fold(
        (Vec::<Vec<&KeyHint<'b, L>>>::new(), 0),
        |(mut rows, used), hint| {
            let hint_width = key_hint_width(hint);
            let extended = used + BETWEEN_KEY_HINTS.width() + hint_width;
            match rows.last_mut() {
                Some(row) if extended <= width => {
                    row.push(hint);
                    (rows, extended)
                }
                _ => {
                    rows.push(vec![hint]);
                    (rows, 1 + hint_width)
                }
            }
        },
    );
    rows
}

fn render_key_hints<L: AsRef<str>>(
    frame: &mut Frame<'_>,
    row: Rect,
    hints: &[&KeyHint<'_, L>],
    hit_map: &mut HitMap,
) {
    let mut spans = Vec::with_capacity(hints.len() * 3);
    let mut column = row.x + 1;
    for (index, hint) in hints.iter().enumerate() {
        let (key, label, target) = hint;
        let between = if index == 0 { " " } else { BETWEEN_KEY_HINTS };
        if index > 0 {
            column += between.width() as u16;
        }
        let width = key_hint_width(hint) as u16;
        if let Some(target) = target {
            hit_map.push_target(Rect::new(column, row.y, width, 1), target.clone());
        }
        column += width;
        spans.extend([
            Span::styled(between, Style::default().fg(text_faint_color())),
            Span::styled(
                (*key).to_owned(),
                accent_style().add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!(" {}", label.as_ref()), text_muted_style()),
        ]);
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), row);
}

pub(crate) const fn current_choice_mark(is_current: bool) -> &'static str {
    if is_current { "● " } else { "  " }
}

pub(crate) fn full_row(
    selected: bool,
    width: usize,
    left: &str,
    right: &str,
    left_color: Color,
    right_color: Color,
) -> Line<'static> {
    let (bg, gutter) = if selected {
        (row_focus_bg(), FOCUS_GUTTER)
    } else {
        (surface_bg(), EMPTY_GUTTER)
    };
    let focus_modifier = if selected {
        crate::tui_app::theme::focus_modifier()
    } else {
        Modifier::empty()
    };
    let mut left_style = Style::default()
        .fg(if selected { accent_color() } else { left_color })
        .bg(bg);
    if selected {
        left_style = left_style.add_modifier(Modifier::BOLD | focus_modifier);
    }
    let gutter_style = accent_style()
        .bg(bg)
        .add_modifier(Modifier::BOLD | focus_modifier);
    let right_style = crate::tui_app::theme::enforce_token_modifiers(
        Style::default()
            .fg(right_color)
            .bg(bg)
            .add_modifier(focus_modifier),
    );
    if !selected {
        left_style = crate::tui_app::theme::enforce_status_modifiers(left_style);
    }
    let left_w = left.width();
    let right_w = right.width();
    let content_w = 2 + left_w + if right.is_empty() { 0 } else { 2 + right_w };
    let mut spans = vec![
        Span::styled(gutter, gutter_style),
        Span::styled(left.to_owned(), left_style),
    ];
    if !right.is_empty() {
        spans.push(Span::styled(format!("  {right}"), right_style));
    }
    if content_w < width {
        spans.push(Span::styled(
            " ".repeat(width - content_w),
            Style::default().bg(bg).add_modifier(focus_modifier),
        ));
    }
    Line::from(spans)
}

pub(crate) const SEARCH_LABEL_WIDTH: u16 = 9;
const SEARCH_RESERVED_WIDTH: u16 = 18;

pub(crate) fn search_input_width(row_width: u16) -> usize {
    usize::from(row_width.saturating_sub(SEARCH_RESERVED_WIDTH))
}

pub(crate) fn toast_color(kind: ToastKind) -> Color {
    match kind {
        ToastKind::Info => tool_color(),
        ToastKind::Success => ok_color(),
        ToastKind::Error | ToastKind::RefusedInput => err_color(),
    }
}

pub(crate) fn button_span(label: &str, focused: bool, accent: Color) -> Span<'static> {
    if focused {
        Span::styled(format!(" {label} "), filled_style(accent))
    } else {
        Span::styled(
            format!(" [{label}] "),
            Style::default().fg(accent).add_modifier(Modifier::BOLD),
        )
    }
}
