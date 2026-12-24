use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

use super::ui_chrome::{
    EMPTY_GUTTER, FOCUS_GUTTER, accent_color, accent_style, row_focus_bg, surface_bg,
    text_faint_color, text_muted_color,
};

pub(crate) fn compose_lr_line(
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

pub(crate) fn styled_field_row(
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

pub(crate) fn scroll_to_selection(
    scroll: usize,
    selected: usize,
    total_rows: usize,
    viewport_rows: usize,
) -> usize {
    let max_scroll = total_rows.saturating_sub(viewport_rows);
    let start = scroll.min(max_scroll);
    if selected < start {
        selected
    } else if viewport_rows > 0 && selected >= start + viewport_rows {
        (selected + 1).saturating_sub(viewport_rows).min(max_scroll)
    } else {
        start
    }
}
