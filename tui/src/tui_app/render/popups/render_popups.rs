use acpc_core::slash_commands::SlashCommandSource;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use super::completion_popup::{
    CompletionRowStyle, PopupRows, detail_lines, muted_line, open_popup, popup_width, popup_window,
    render_popup_lines, rule_line,
};
use crate::strings::commands;
use crate::tui_app::commands::SlashMatch;
use crate::tui_app::render::{pad_width, truncate_width};
use crate::tui_app::theme::{
    accent_color, surface_bg, text_faint_color, text_muted_style, text_strong_color,
};
use crate::tui_app::ui_chrome::{HitMap, HitTarget, current_choice_mark};

const MAX_VISIBLE_COMMANDS: usize = 18;

struct SlashRow<'a> {
    item: &'a SlashMatch,
    label: String,
    source: String,
}

impl SlashRow<'_> {
    fn description(&self) -> &str {
        self.item.unified.description.as_deref().unwrap_or("")
    }
}

fn widest<'a>(texts: impl Iterator<Item = &'a str>) -> usize {
    texts.map(UnicodeWidthStr::width).max().unwrap_or(0)
}

fn natural_width(rows: &[SlashRow<'_>]) -> usize {
    let columns = 10
        + widest(rows.iter().map(|row| row.label.as_str()))
        + widest(rows.iter().map(|row| row.source.as_str()))
        + widest(rows.iter().map(SlashRow::description));
    columns.max(t!(commands::POPUP_HINTS).width() + 2)
}

struct SlashColumns {
    row: usize,
    label: usize,
    badge: usize,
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

fn row_label(item: &SlashMatch) -> String {
    match &item.unified.matched_alias {
        Some(alias) => format!("{} ({alias})", item.unified.display_token),
        None => item.unified.display_token.clone(),
    }
}

fn slash_source(item: &SlashMatch) -> String {
    match &item.unified.source {
        SlashCommandSource::BuiltIn { .. } => String::new(),
        SlashCommandSource::Harness { harness, .. } => format!("[{harness}]"),
    }
}

fn harness_name(item: &SlashMatch) -> &str {
    match &item.unified.source {
        SlashCommandSource::BuiltIn { .. } => "",
        SlashCommandSource::Harness { harness, .. } => harness,
    }
}

fn slash_detail(item: &SlashMatch) -> Vec<String> {
    let title = format!("{} {}", slash_label(item), slash_source(item));
    let mut lines = vec![title.trim_end().to_owned()];
    if let Some(description) = &item.unified.description
        && !description.trim().is_empty()
    {
        lines.push(description.trim().to_owned());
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

fn is_harness_command(item: &SlashMatch) -> bool {
    matches!(&item.unified.source, SlashCommandSource::Harness { .. })
}

fn harness_section_start(input: &str, matches: &[SlashMatch]) -> Option<usize> {
    if input != "/" || matches.iter().all(is_harness_command) {
        return None;
    }
    matches.iter().position(is_harness_command)
}

fn slash_columns(rows: &[SlashRow<'_>], row_width: usize) -> SlashColumns {
    let natural_label = widest(rows.iter().map(|row| row.label.as_str()));
    let natural_badge = widest(rows.iter().map(|row| row.source.as_str()));
    let flexible = row_width.saturating_sub(6);
    let badge = natural_badge.min(flexible / 3);
    SlashColumns {
        row: row_width,
        label: natural_label.min(flexible.saturating_sub(badge)),
        badge,
    }
}

pub(crate) fn render_slash_popup(
    frame: &mut Frame<'_>,
    anchor: Rect,
    input: &str,
    matches: &[SlashMatch],
    selected: usize,
    hit_map: &mut HitMap,
) {
    let marks_current = matches.iter().any(|item| item.is_current);
    let mark = |item: &SlashMatch| {
        if marks_current {
            current_choice_mark(item.is_current)
        } else {
            ""
        }
    };
    let rows = matches
        .iter()
        .map(|item| SlashRow {
            item,
            label: format!("{}{}", mark(item), row_label(item)),
            source: slash_source(item),
        })
        .collect::<Vec<_>>();
    let focused = selected.min(matches.len().saturating_sub(1));
    let Some(focused_item) = matches.get(focused) else {
        return;
    };
    let (x, width) = popup_width(frame, anchor, natural_width(&rows));
    let row_width = width.saturating_sub(2) as usize;
    if row_width < 8 {
        return;
    }
    let columns = slash_columns(&rows, row_width);
    let section_start = harness_section_start(input, matches);
    let detail_capacity =
        (anchor.y as usize).saturating_sub(5 + usize::from(section_start.is_some()));
    let detail_rows = detail_lines(&slash_detail(focused_item), row_width, detail_capacity);
    let window = popup_window(
        anchor.y,
        matches.len(),
        focused,
        detail_rows.len(),
        MAX_VISIBLE_COMMANDS,
        |start, visible| {
            usize::from(
                section_start.is_some_and(|index| index >= start && index < start + visible),
            )
        },
    );
    if anchor.y < window.height {
        return;
    }
    let popup = Rect::new(x, anchor.y - window.height, width, window.height);
    open_popup(frame, popup, hit_map);

    let mut lines = Vec::new();
    for (index, row) in rows
        .iter()
        .enumerate()
        .skip(window.start)
        .take(window.visible)
    {
        if section_start == Some(index) {
            let section =
                t!(commands::HARNESS_SECTION, harness = harness_name(row.item)).into_owned();
            lines.push(section_line(&section, row_width));
        }
        hit_map.push_target(
            Rect::new(
                popup.x + 1,
                popup.y + 1 + lines.len() as u16,
                popup.width.saturating_sub(2),
                1,
            ),
            HitTarget::SlashItem(index),
        );
        lines.push(slash_row_line(row, index == focused, &columns));
    }
    let shown = PopupRows {
        drawn: lines.len(),
        start: window.start,
        visible: window.visible,
        total: matches.len(),
    };
    lines.push(rule_line(row_width));
    lines.extend(detail_rows);
    lines.push(muted_line(t!(commands::POPUP_HINTS).into_owned()));
    render_popup_lines(frame, popup, t!(commands::POPUP_TITLE), lines, &shown);
}

fn slash_row_line(row: &SlashRow<'_>, selected: bool, columns: &SlashColumns) -> Line<'static> {
    let style = CompletionRowStyle::new(selected);
    let label_color = if selected {
        accent_color()
    } else {
        text_strong_color()
    };
    let muted = text_muted_style()
        .bg(style.background)
        .add_modifier(style.focus);
    let label = pad_width(&truncate_width(&row.label, columns.label), columns.label);
    let badge = pad_width(&truncate_width(&row.source, columns.badge), columns.badge);
    let badge_gap = if columns.badge == 0 { 0 } else { 2 };
    let fixed_width = 2 + columns.label + 2 + columns.badge + badge_gap;
    let description = truncate_width(row.description(), columns.row.saturating_sub(fixed_width));
    let spans = vec![
        style.marker_span(),
        Span::styled(
            label,
            Style::default()
                .fg(label_color)
                .bg(style.background)
                .add_modifier(Modifier::BOLD | style.focus),
        ),
        style.blank_span(2),
        Span::styled(badge, muted),
        style.blank_span(badge_gap),
        Span::styled(description, muted),
    ];
    style.filled_line(spans, columns.row)
}
