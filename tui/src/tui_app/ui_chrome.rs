use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};
use unicode_width::UnicodeWidthStr;

use crate::tui_app::theme::{
    CRUMB_SEP, DIVIDER_ACTIVE, DIVIDER_IDLE, EMPTY_GUTTER, FOCUS_GUTTER, HAIRLINE, SCROLL_THUMB,
    SCROLL_TRACK, accent_color, accent_style, border_color, border_focus_color, canvas_bg,
    hover_bg, row_focus_bg, scroll_thumb_color, scroll_track_color, surface_bg, text_faint_color,
    text_muted_color, text_muted_style, text_strong_style,
};

pub use crate::tui_app::hit_targets::{
    DividerId, DividerMetrics, HitMap, HitTarget, ScrollZone, ScrollbarMetrics,
};

pub fn render_scrollbar(
    frame: &mut Frame<'_>,
    area: Rect,
    total_items: usize,
    viewport_items: usize,
    offset: usize,
    dragging: bool,
) -> Option<ScrollbarMetrics> {
    render_scrollbar_impl(
        frame,
        area,
        total_items,
        viewport_items,
        offset,
        dragging,
        false,
    )
}

pub fn render_scrollbar_always(
    frame: &mut Frame<'_>,
    area: Rect,
    total_items: usize,
    viewport_items: usize,
    offset: usize,
    dragging: bool,
) -> Option<ScrollbarMetrics> {
    render_scrollbar_impl(
        frame,
        area,
        total_items,
        viewport_items,
        offset,
        dragging,
        true,
    )
}

fn render_scrollbar_impl(
    frame: &mut Frame<'_>,
    area: Rect,
    total_items: usize,
    viewport_items: usize,
    offset: usize,
    dragging: bool,
    always: bool,
) -> Option<ScrollbarMetrics> {
    if (!always && total_items <= viewport_items) || area.width == 0 || area.height == 0 {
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

pub fn render_divider(frame: &mut Frame<'_>, rect: Rect, active: bool) {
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

pub fn panel_block(_title: &str, _focused: bool) -> Block<'static> {
    Block::default().style(Style::default().bg(surface_bg()))
}

pub fn render_screen_chrome(
    frame: &mut Frame<'_>,
    area: Rect,
    breadcrumbs: &[&str],
    right_spans: Vec<Span<'static>>,
    action_hints: &[(&str, &str, Option<HitTarget>)],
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
                text_strong_style().add_modifier(Modifier::BOLD)
            } else if idx == 0 {
                accent_style().add_modifier(Modifier::BOLD)
            } else {
                text_muted_style()
            },
        ));
    }
    let title_line = compose_lr_line(left_spans, right_spans, area.width as usize);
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
    let bottom_y = area.y + area.height - 1;
    frame.render_widget(
        Paragraph::new(Span::styled(rule, Style::default().fg(border_color()))),
        Rect::new(area.x, bottom_y - 1, area.width, 1),
    );
    render_action_bar(
        frame,
        Rect::new(area.x, bottom_y, area.width, 1),
        action_hints,
        hit_map,
    );

    Rect::new(
        area.x,
        area.y + 2,
        area.width,
        area.height.saturating_sub(4),
    )
}

pub fn render_dock_chrome(
    frame: &mut Frame<'_>,
    area: Rect,
    desired_height: u16,
    title: &str,
    right_hint: &str,
    hit_map: &mut HitMap,
) -> Rect {
    let max_h = ((area.height as u32 * 58) / 100).max(8) as u16;
    let height = desired_height
        .saturating_add(1)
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
    let mut title_spans = vec![
        Span::raw(" "),
        Span::styled(
            title.to_owned(),
            text_strong_style().add_modifier(Modifier::BOLD),
        ),
    ];
    if !right_hint.is_empty() {
        let left_w = title.width() + 1;
        let hint_w = right_hint.width() + 2;
        if left_w + hint_w + 1 < dock.width as usize {
            title_spans.push(Span::raw(" ".repeat(dock.width as usize - left_w - hint_w)));
            title_spans.push(Span::styled(format!(" {right_hint} "), text_muted_style()));
            let hint_x = dock.x + dock.width.saturating_sub(hint_w as u16) + 1;
            if let Some(pos) = right_hint.find("Ctrl+N new") {
                let col_offset = right_hint[..pos].width() as u16;
                hit_map.push_target(
                    Rect::new(
                        hint_x.saturating_add(col_offset),
                        dock.y + 1,
                        "Ctrl+N new".width() as u16,
                        1,
                    ),
                    HitTarget::NewSession,
                );
            }
            if let Some(pos) = right_hint.find("Esc") {
                let col_offset = right_hint[..pos].width() as u16;
                let label = right_hint[pos..]
                    .split('·')
                    .next()
                    .unwrap_or("Esc")
                    .trim_end();
                hit_map.push_target(
                    Rect::new(
                        hint_x.saturating_add(col_offset),
                        dock.y + 1,
                        label.width() as u16,
                        1,
                    ),
                    HitTarget::CloseOverlay,
                );
            }
        }
    }
    frame.render_widget(
        Paragraph::new(Line::from(title_spans)),
        Rect::new(dock.x, dock.y + 1, dock.width, 1),
    );
    frame.render_widget(
        Paragraph::new(Span::styled(
            HAIRLINE.repeat(dock.width as usize),
            Style::default().fg(border_color()).bg(surface_bg()),
        )),
        Rect::new(dock.x, dock.y + dock.height - 1, dock.width, 1),
    );
    Rect::new(
        dock.x,
        dock.y + 2,
        dock.width,
        dock.height.saturating_sub(3),
    )
}

pub fn render_action_bar(
    frame: &mut Frame<'_>,
    area: Rect,
    hints: &[(&str, &str, Option<HitTarget>)],
    hit_map: &mut HitMap,
) {
    let mut spans = vec![Span::raw(" ")];
    let mut col = area.x + 1;
    let limit = area.x + area.width;
    for (idx, (key, label, target)) in hints.iter().enumerate() {
        let sep_w = if idx > 0 { 3u16 } else { 0 };
        let item_w = (key.width() + 1 + label.width()) as u16;
        if col + sep_w + item_w > limit {
            break;
        }
        if idx > 0 {
            spans.push(Span::styled(" · ", Style::default().fg(text_faint_color())));
            col += sep_w;
        }
        let start_col = col;
        spans.push(Span::styled(
            (*key).to_owned(),
            accent_style().add_modifier(Modifier::BOLD),
        ));
        spans.push(Span::styled(format!(" {label}"), text_muted_style()));
        if let Some(target) = target {
            hit_map.push_target(Rect::new(start_col, area.y, item_w, 1), target.clone());
        }
        col += item_w;
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

pub fn full_row(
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

pub fn button_span(label: &str, focused: bool, accent: Color) -> Span<'static> {
    if focused {
        Span::styled(
            format!(" {label} "),
            Style::default()
                .fg(crate::tui_app::theme::on_accent_color())
                .bg(accent)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled(
            format!(" [{label}] "),
            Style::default().fg(accent).add_modifier(Modifier::BOLD),
        )
    }
}

pub fn compose_lr_line(
    mut left: Vec<Span<'static>>,
    right: Vec<Span<'static>>,
    width: usize,
) -> Line<'static> {
    let left_w: usize = left.iter().map(|s| s.content.as_ref().width()).sum();
    let right_w: usize = right.iter().map(|s| s.content.as_ref().width()).sum();
    let limit = width.saturating_sub(1);
    if right_w > 0 && left_w + 2 + right_w <= limit {
        left.push(Span::raw(" ".repeat(limit - left_w - right_w)));
        left.extend(right);
    }
    Line::from(left)
}

pub fn apply_hover_highlight(buffer: &mut Buffer, hit_map: &HitMap, target: Option<&HitTarget>) {
    let Some(target) = target else {
        return;
    };
    if matches!(target, HitTarget::Composer) {
        return;
    }
    let Some(rect) = hit_map.rect_for_target(target) else {
        return;
    };
    let area = buffer.area;
    if area.width == 0 || area.height == 0 {
        return;
    }
    let max_row = area.y + area.height - 1;
    let max_col = area.x + area.width - 1;
    let r_from = rect.y.clamp(area.y, max_row);
    let r_to = rect
        .y
        .saturating_add(rect.height)
        .saturating_sub(1)
        .clamp(area.y, max_row);
    let c_from = rect.x.clamp(area.x, max_col);
    let c_to = rect
        .x
        .saturating_add(rect.width)
        .saturating_sub(1)
        .clamp(area.x, max_col);
    for row in r_from..=r_to {
        for col in c_from..=c_to {
            if let Some(cell) = buffer.cell_mut((col, row))
                && !cell.symbol().trim().is_empty()
            {
                match crate::tui_app::theme::active_theme() {
                    crate::tui_app::theme::ThemeId::Light
                    | crate::tui_app::theme::ThemeId::Dark => {
                        cell.set_bg(hover_bg());
                    }
                    _ => {
                        cell.modifier.insert(Modifier::REVERSED | Modifier::BOLD);
                    }
                }
            }
        }
    }
}

pub fn styled_field_row(
    focused: bool,
    width: usize,
    label: &str,
    label_width: usize,
    value_spans: Vec<Span<'static>>,
    hint: &str,
) -> Line<'static> {
    let bg = if focused {
        row_focus_bg()
    } else {
        surface_bg()
    };
    let gutter = if focused { FOCUS_GUTTER } else { EMPTY_GUTTER };
    let focus_modifier = if focused {
        crate::tui_app::theme::focus_modifier()
    } else {
        Modifier::empty()
    };
    let mut label_style = Style::default()
        .fg(if focused {
            accent_color()
        } else {
            text_muted_color()
        })
        .bg(bg);
    if focused {
        label_style = label_style.add_modifier(Modifier::BOLD | focus_modifier);
    } else {
        label_style = crate::tui_app::theme::enforce_token_modifiers(label_style);
    }
    let mut spans = vec![
        Span::styled(
            gutter,
            accent_style()
                .bg(bg)
                .add_modifier(Modifier::BOLD | focus_modifier),
        ),
        Span::styled(
            crate::tui_app::text_sanitize::pad_display_width(label, label_width),
            label_style,
        ),
    ];
    spans.extend(value_spans.into_iter().map(|mut span| {
        if span.style.bg.is_none() {
            span.style = span.style.bg(bg);
        }
        if focused {
            span.style = span.style.add_modifier(focus_modifier);
        }
        span.style = crate::tui_app::theme::enforce_token_modifiers(span.style);
        span
    }));
    if !hint.is_empty() {
        spans.push(Span::styled(
            format!("  {hint}"),
            Style::default()
                .fg(text_faint_color())
                .bg(bg)
                .add_modifier(focus_modifier),
        ));
    }
    let used: usize = spans.iter().map(|s| s.content.as_ref().width()).sum();
    if used < width {
        spans.push(Span::styled(
            " ".repeat(width - used),
            Style::default().bg(bg).add_modifier(focus_modifier),
        ));
    }
    Line::from(spans)
}

pub(crate) fn preserve_inner_spaces(frame: &mut Frame<'_>, area: Rect) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let buffer = frame.buffer_mut();
    for row in area.y..area.y.saturating_add(area.height) {
        let start = area.x;
        let end = area.x.saturating_add(area.width);
        let mut first = None;
        let mut last = None;
        for col in start..end {
            if let Some(cell) = buffer.cell((col, row))
                && !cell.symbol().trim().is_empty()
            {
                first.get_or_insert(col);
                last = Some(col);
            }
        }
        let Some(first) = first else {
            continue;
        };
        let Some(last) = last else {
            continue;
        };
        let mut skip_cols = 0usize;
        for col in first..=last {
            if skip_cols > 0 {
                skip_cols -= 1;
                continue;
            }
            if let Some(cell) = buffer.cell_mut((col, row)) {
                let sym = cell.symbol();
                let w = sym.width();
                if w > 1 {
                    skip_cols = w - 1;
                    continue;
                }
                if sym == " "
                    && cell.fg == ratatui::style::Color::Reset
                    && !cell.modifier.intersects(
                        Modifier::REVERSED | Modifier::UNDERLINED | Modifier::CROSSED_OUT,
                    )
                {
                    cell.set_fg(accent_color());
                }
            }
        }
    }
}
