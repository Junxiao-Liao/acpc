use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};
use unicode_width::UnicodeWidthStr;

use rust_i18n::t;

use crate::strings::commands;
use crate::tui_app::commands::SlashMatch;
use crate::tui_app::markdown::wrap_source_plain;
use crate::tui_app::render::truncate_width;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    accent_color, accent_style, border_focus_color, row_focus_bg, surface_bg, text_faint_color,
    text_muted_style, text_strong_color,
};
use crate::tui_app::ui_chrome::{HitMap, HitTarget};

fn pad_width(text: &str, width: usize) -> String {
    let used = text.width();
    if used >= width {
        return text.to_owned();
    }
    format!("{}{}", text, " ".repeat(width - used))
}

fn popup_width(frame: &Frame<'_>, anchor: Rect, natural: usize) -> (u16, u16) {
    let area = frame.area();
    let maximum = area.width.saturating_sub(4).max(1);
    let minimum = 24.min(maximum);
    let width = (natural.min(u16::MAX as usize) as u16).min(maximum).max(minimum);
    let preferred = anchor.x.saturating_add(2);
    let x = if preferred.saturating_add(width) <= area.right() {
        preferred
    } else {
        area.right().saturating_sub(width)
    };
    (x, width.max(1))
}

fn slash_label(item: &SlashMatch) -> String {
    let mut aliases = item.unified.aliases.clone();
    if let Some(matched) = &item.unified.matched_alias
        && let Some(index) = aliases.iter().position(|alias| alias == matched)
    {
        let alias = aliases.remove(index);
        aliases.insert(0, alias);
    }
    let base = if aliases.is_empty() {
        item.unified.display_token.clone()
    } else {
        format!("{} ({})", item.unified.display_token, aliases.join(", "))
    };
    match &item.unified.input_hint {
        Some(hint) if !hint.trim().is_empty() => format!("{base} {}", hint.trim()),
        _ => base,
    }
}

fn slash_source(item: &SlashMatch) -> String {
    match &item.unified.source {
        acpc_core::slash_commands::SlashCommandSource::BuiltIn { .. } => {
            t!(commands::SOURCE_ACPC).into_owned()
        }
        acpc_core::slash_commands::SlashCommandSource::Harness { harness, .. } => harness.clone(),
    }
}

fn slash_detail(item: &SlashMatch) -> Vec<String> {
    let mut lines = vec![format!("{} [{}]", slash_label(item), slash_source(item))];
    if let Some(description) = &item.unified.description
        && !description.trim().is_empty()
    {
        lines.push(description.trim().to_owned());
    }
    lines
}

fn detail_lines(details: &[String], width: usize, maximum: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    if width == 0 {
        return lines;
    }
    for detail in details {
        for row in wrap_source_plain(detail, width) {
            if lines.len() >= maximum {
                return lines;
            }
            lines.push(Line::from(Span::styled(row, text_muted_style().bg(surface_bg()))));
        }
    }
    lines
}

fn section_line(label: &str, width: usize) -> Line<'static> {
    let label_width = label.width();
    let remaining = width.saturating_sub(label_width + 2);
    let left = remaining / 2;
    let right = remaining - left;
    Line::from(Span::styled(
        format!("{} {} {}", "─".repeat(left), label, "─".repeat(right)),
        Style::default().fg(text_faint_color()).bg(surface_bg()),
    ))
}

pub(crate) fn render_slash_popup(
    frame: &mut Frame<'_>,
    anchor: Rect,
    input: &str,
    matches: &[SlashMatch],
    selected: usize,
    hit_map: &mut HitMap,
) {
    if matches.is_empty() {
        return;
    }
    let labels = matches.iter().map(slash_label).collect::<Vec<_>>();
    let sources = matches.iter().map(slash_source).collect::<Vec<_>>();
    let label_width_natural = labels.iter().map(|label| label.width()).max().unwrap_or(0);
    let badge_width_natural = sources
        .iter()
        .map(|source| source.width() + 2)
        .max()
        .unwrap_or(0);
    let natural = matches
        .iter()
        .enumerate()
        .map(|(index, item)| {
            2 + labels[index].width()
                + 2
                + sources[index].width()
                + 2
                + 2
                + item
                    .unified
                    .description
                    .as_deref()
                    .unwrap_or("")
                    .width()
                + 4
        })
        .max()
        .unwrap_or(32);
    let (x, width) = popup_width(frame, anchor, natural.max(32));
    let row_width = width.saturating_sub(2) as usize;
    if row_width < 8 {
        return;
    }
    let flexible_width = row_width.saturating_sub(6);
    let badge_width = if flexible_width == 0 {
        0
    } else {
        badge_width_natural
            .min((flexible_width / 3).max(1))
            .min(flexible_width)
    };
    let label_width = label_width_natural.min(flexible_width.saturating_sub(badge_width));
    let focused = selected.min(matches.len().saturating_sub(1));
    let details = slash_detail(&matches[focused]);
    let has_builtins = matches.iter().any(|item| {
        matches!(
            &item.unified.source,
            acpc_core::slash_commands::SlashCommandSource::BuiltIn { .. }
        )
    });
    let has_harness = matches.iter().any(|item| {
        matches!(
            &item.unified.source,
            acpc_core::slash_commands::SlashCommandSource::Harness { .. }
        )
    });
    let use_sections = input == "/" && has_builtins && has_harness;
    let first_harness = matches.iter().position(|item| {
        matches!(
            &item.unified.source,
            acpc_core::slash_commands::SlashCommandSource::Harness { .. }
        )
    });
    let detail_capacity = (anchor.y as usize).saturating_sub(5 + (if use_sections { 1 } else { 0 }));
    let detail_rows = detail_lines(&details, row_width, detail_capacity);
    let mut visible = matches.len().min(8).max(1);
    let mut height = 0u16;
    let mut start = 0usize;
    let mut section_count = 0usize;
    loop {
        start = focused.saturating_sub(visible.saturating_sub(1));
        section_count = if use_sections
            && first_harness.is_some_and(|index| index >= start && index < start + visible)
        {
            1
        } else {
            0
        };
        let content = visible + section_count + 1 + detail_rows.len() + 1;
        height = content as u16 + 2;
        if height <= anchor.y || visible == 1 {
            break;
        }
        visible -= 1;
    }
    if anchor.y < height || width == 0 {
        return;
    }
    let popup = Rect::new(x, anchor.y - height, width, height);
    frame.render_widget(Clear, popup);
    hit_map.mask_rect(popup);

    let mut lines = Vec::new();
    let mut target_y = popup.y + 1;
    let mut section_inserted = false;
    for (offset, item) in matches[start..(start + visible).min(matches.len())]
        .iter()
        .enumerate()
    {
        let abs = start + offset;
        if use_sections && !section_inserted && first_harness == Some(abs) {
            let source = t!(commands::HARNESS_SECTION, harness = slash_source(item)).into_owned();
            lines.push(section_line(&source, row_width));
            target_y += 1;
            section_inserted = true;
        }
        let is_sel = abs == focused;
        let bg = if is_sel { row_focus_bg() } else { surface_bg() };
        let focus = if is_sel {
            crate::tui_app::theme::focus_modifier()
        } else {
            Modifier::empty()
        };
        let marker = if is_sel { "▸ " } else { "  " };
        let label = pad_width(&truncate_width(&labels[abs], label_width), label_width);
        let badge = pad_width(
            &truncate_width(&format!("[{}]", sources[abs]), badge_width),
            badge_width,
        );
        let fixed = 2 + label_width + 2 + badge_width + 2;
        let description_width = row_width.saturating_sub(fixed);
        let description = item
            .unified
            .description
            .as_deref()
            .map(|description| truncate_width(description, description_width))
            .unwrap_or_default();
        let mut spans = vec![
            Span::styled(
                marker,
                accent_style().bg(bg).add_modifier(Modifier::BOLD | focus),
            ),
            Span::styled(
                label,
                Style::default()
                    .fg(if is_sel {
                        accent_color()
                    } else {
                        text_strong_color()
                    })
                    .bg(bg)
                    .add_modifier(Modifier::BOLD | focus),
            ),
            Span::styled("  ", Style::default().bg(bg).add_modifier(focus)),
            Span::styled(
                badge,
                text_muted_style().bg(bg).add_modifier(focus),
            ),
            Span::styled("  ", Style::default().bg(bg).add_modifier(focus)),
            Span::styled(
                description,
                text_muted_style().bg(bg).add_modifier(focus),
            ),
        ];
        let used: usize = spans.iter().map(|span| span.content.as_ref().width()).sum();
        if used < row_width {
            spans.push(Span::styled(
                " ".repeat(row_width - used),
                Style::default().bg(bg).add_modifier(focus),
            ));
        }
        lines.push(Line::from(spans));
        hit_map.push_target(
            Rect::new(
                popup.x + 1,
                target_y,
                popup.width.saturating_sub(2),
                1,
            ),
            HitTarget::SlashItem(abs),
        );
        target_y += 1;
    }
    lines.push(Line::from(Span::styled(
        "─".repeat(row_width),
        Style::default().fg(text_faint_color()).bg(surface_bg()),
    )));
    lines.extend(detail_rows);
    lines.push(Line::from(Span::styled(
        t!(commands::POPUP_HINTS).into_owned(),
        text_muted_style().bg(surface_bg()),
    )));
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .style(Style::default().bg(surface_bg()))
        .border_style(Style::default().fg(border_focus_color()).bg(surface_bg()))
        .title(Span::styled(
            t!(commands::POPUP_TITLE),
            text_muted_style().bg(surface_bg()),
        ));
    frame.render_widget(Paragraph::new(lines).block(block), popup);
}

fn truncate_path_start(path: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    if path.width() <= width {
        return path.to_owned();
    }
    if width == 1 {
        return "…".to_owned();
    }
    let mut suffix = String::new();
    let mut used = 0usize;
    for ch in path.chars().rev() {
        let ch_width = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + ch_width + 1 > width {
            break;
        }
        suffix.insert(0, ch);
        used += ch_width;
    }
    format!("…{suffix}")
}

pub(crate) fn render_file_popup(
    frame: &mut Frame<'_>,
    anchor: Rect,
    state: &TuiState,
    hit_map: &mut HitMap,
) {
    let Some(token) = crate::tui_app::file_completion::at_token_at_cursor(
        state.composer.editor.text(),
        state.composer.editor.cursor(),
    ) else {
        return;
    };
    if state
        .composer.file_popup_dismissed
        .as_ref()
        .is_some_and(|dismissed| dismissed.0 == token.start && dismissed.1 == token.query)
    {
        return;
    }
    let loading = state.composer.file_index_loading && state.composer.file_index.is_none();
    let candidates = state
        .composer.file_index
        .as_ref()
        .map(|index| crate::tui_app::file_completion::match_files(&token.query, index, 8))
        .unwrap_or_default();
    if !loading && candidates.is_empty() {
        return;
    }
    let natural = candidates
        .iter()
        .map(|candidate| candidate.path.width() + 6)
        .max()
        .unwrap_or(32)
        .max(t!(commands::FILES_SCANNING).as_ref().width() + 6);
    let (x, width) = popup_width(frame, anchor, natural.max(32));
    let row_width = width.saturating_sub(2) as usize;
    let focused = state
        .composer.file_popup_selected
        .min(candidates.len().saturating_sub(1));
    let detail_capacity = (anchor.y as usize).saturating_sub(5);
    let detail_rows = if candidates.is_empty() {
        Vec::new()
    } else {
        detail_lines(&[candidates[focused].path.clone()], row_width, detail_capacity)
    };
    let mut visible = candidates.len().min(8).max(1);
    let loading_extra = usize::from(loading && !candidates.is_empty());
    let mut height = 0u16;
    loop {
        let content = visible + loading_extra + 1 + detail_rows.len() + 1;
        height = content as u16 + 2;
        if height <= anchor.y || visible == 1 {
            break;
        }
        visible -= 1;
    }
    if anchor.y < height {
        return;
    }
    let popup = Rect::new(x, anchor.y - height, width, height);
    frame.render_widget(Clear, popup);
    hit_map.mask_rect(popup);

    let start = focused.saturating_sub(visible.saturating_sub(1));
    let mut lines = Vec::with_capacity(visible);
    for (offset, candidate) in candidates[start..(start + visible).min(candidates.len())]
        .iter()
        .enumerate()
    {
        let abs = start + offset;
        let is_sel = abs == focused;
        let bg = if is_sel { row_focus_bg() } else { surface_bg() };
        let focus = if is_sel {
            crate::tui_app::theme::focus_modifier()
        } else {
            Modifier::empty()
        };
        let marker = if is_sel { "▸ " } else { "  " };
        let path_text = truncate_path_start(&candidate.path, row_width.saturating_sub(2));
        let mut spans = vec![
            Span::styled(
                marker,
                accent_style().bg(bg).add_modifier(Modifier::BOLD | focus),
            ),
            Span::styled(
                path_text,
                Style::default()
                    .fg(if is_sel {
                        accent_color()
                    } else if candidate.deprioritized {
                        text_faint_color()
                    } else {
                        text_strong_color()
                    })
                    .bg(bg)
                    .add_modifier(if is_sel {
                        Modifier::BOLD | focus
                    } else {
                        Modifier::empty()
                    }),
            ),
        ];
        let used: usize = spans.iter().map(|span| span.content.as_ref().width()).sum();
        if used < row_width {
            spans.push(Span::styled(
                " ".repeat(row_width - used),
                Style::default().bg(bg).add_modifier(focus),
            ));
        }
        lines.push(Line::from(spans));
        hit_map.push_target(
            Rect::new(
                popup.x + 1,
                popup.y + 1 + offset as u16,
                popup.width.saturating_sub(2),
                1,
            ),
            HitTarget::FileCompletion(abs),
        );
    }
    if loading {
        lines.push(Line::from(Span::styled(
            pad_width(t!(commands::FILES_SCANNING).as_ref(), row_width),
            text_muted_style().bg(surface_bg()),
        )));
    }
    lines.push(Line::from(Span::styled(
        "─".repeat(row_width),
        Style::default().fg(text_faint_color()).bg(surface_bg()),
    )));
    lines.extend(detail_rows);
    lines.push(Line::from(Span::styled(
        t!(commands::FILES_POPUP_HINTS).into_owned(),
        text_muted_style().bg(surface_bg()),
    )));
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .style(Style::default().bg(surface_bg()))
        .border_style(Style::default().fg(border_focus_color()).bg(surface_bg()))
        .title(Span::styled(
            t!(commands::FILES_POPUP_TITLE),
            text_muted_style().bg(surface_bg()),
        ));
    frame.render_widget(Paragraph::new(lines).block(block), popup);
}
