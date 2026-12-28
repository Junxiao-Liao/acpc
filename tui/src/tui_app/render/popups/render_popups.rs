use acpc_core::slash_commands::SlashCommandSource;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use super::completion_popup::{
    CompletionRowStyle, PopupRows, detail_lines, muted_line, open_popup, popup_width,
    render_popup_lines, rule_line,
};
use crate::strings::commands;
use crate::tui_app::commands::SlashMatch;
use crate::tui_app::render::{pad_width, truncate_width};
use crate::tui_app::theme::{
    accent_color, surface_bg, text_faint_color, text_muted_style, text_strong_color,
};
use crate::tui_app::ui_chrome::{HitMap, HitTarget, current_choice_mark};

const MOST_DETAIL_ROWS: usize = 6;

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
    let mut lines = vec![slash_label(item)];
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
    (input == "/")
        .then(|| matches.iter().position(is_harness_command))
        .flatten()
}

struct ShownCommands {
    start: usize,
    visible: usize,
    section_row: Option<usize>,
}

fn shown_commands(
    total: usize,
    focused: usize,
    rows: usize,
    section_start: Option<usize>,
) -> ShownCommands {
    let first_shown = |visible: usize| focused.saturating_sub(visible.saturating_sub(1));
    let start = first_shown(rows);
    let Some(section) = section_start.filter(|section| *section < start + rows) else {
        return ShownCommands {
            start,
            visible: rows.min(total),
            section_row: None,
        };
    };
    let visible = rows.saturating_sub(1).max(1);
    let start = first_shown(visible);
    ShownCommands {
        start,
        visible: visible.min(total - start),
        section_row: (rows > 1).then(|| section.saturating_sub(start)),
    }
}

fn fixed_detail_lines(
    matches: &[SlashMatch],
    focused: &SlashMatch,
    width: usize,
    most_rows: usize,
) -> Vec<Line<'static>> {
    let lines_of = |item: &SlashMatch| detail_lines(&slash_detail(item), width, usize::MAX);
    let height = matches
        .iter()
        .map(|item| lines_of(item).len())
        .max()
        .unwrap_or_default()
        .min(most_rows);
    let mut lines = lines_of(focused);
    if lines.len() > height {
        lines.truncate(height);
        if let Some(last) = lines.last_mut() {
            let text = format!("{last} …");
            *last = muted_line(truncate_width(&text, width));
        }
    }
    lines.resize(height, Line::default());
    lines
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

pub(crate) struct SlashPopup<'a> {
    pub input: &'a str,
    pub matches: &'a [SlashMatch],
    pub selected: usize,
    pub loading: Option<String>,
}

pub(crate) fn render_slash_popup(
    frame: &mut Frame<'_>,
    anchor: Rect,
    popup: &SlashPopup<'_>,
    hit_map: &mut HitMap,
) {
    let SlashPopup {
        input,
        matches,
        selected,
        loading,
    } = popup;
    let marks_current = matches.iter().any(|item| item.is_current);
    let mark = |item: &SlashMatch| {
        if marks_current {
            current_choice_mark(item.is_current)
        } else {
            ""
        }
    };
    let section_start = harness_section_start(input, matches);
    let rows = matches
        .iter()
        .map(|item| SlashRow {
            item,
            label: format!("{}{}", mark(item), row_label(item)),
            source: match section_start {
                Some(_) => String::new(),
                None => slash_source(item),
            },
        })
        .collect::<Vec<_>>();
    let focused = (*selected).min(matches.len().saturating_sub(1));
    let Some(focused_item) = matches.get(focused) else {
        return;
    };
    let (x, width) = popup_width(frame, anchor, natural_width(&rows));
    let row_width = width.saturating_sub(2) as usize;
    if row_width < 8 {
        return;
    }
    let columns = slash_columns(&rows, row_width);
    let most_detail_rows = MOST_DETAIL_ROWS.min(anchor.y as usize / 3).max(1);
    let detail_rows = fixed_detail_lines(matches, focused_item, row_width, most_detail_rows);
    let rows_around_list = 4 + detail_rows.len() + usize::from(loading.is_some());
    let Some(free_rows) = (anchor.y as usize)
        .checked_sub(rows_around_list)
        .filter(|free| *free > 0)
    else {
        return;
    };
    let list_rows = (matches.len() + usize::from(section_start.is_some())).min(free_rows);
    let shown = shown_commands(matches.len(), focused, list_rows, section_start);
    let height = (list_rows + rows_around_list) as u16;
    let area = Rect::new(x, anchor.y - height, width, height);
    open_popup(frame, area, hit_map);

    let section_row = shown.section_row.zip(section_start);
    let section = section_row.and_then(|(row, start)| {
        let name = harness_name(matches.get(start)?);
        let label = t!(commands::HARNESS_SECTION, harness = name);
        Some((row, section_line(&label, row_width)))
    });
    let mut lines = rows
        .iter()
        .enumerate()
        .skip(shown.start)
        .take(shown.visible)
        .map(|(index, row)| slash_row_line(row, index == focused, &columns))
        .collect::<Vec<_>>();
    let section_row = section.map(|(row, line)| {
        lines.insert(row, line);
        row
    });
    for offset in 0..shown.visible {
        let row = offset + usize::from(section_row.is_some_and(|section| section <= offset));
        hit_map.push_target(
            Rect::new(
                area.x + 1,
                area.y + 1 + row as u16,
                area.width.saturating_sub(2),
                1,
            ),
            HitTarget::SlashItem(shown.start + offset),
        );
    }
    let popup_rows = PopupRows {
        drawn: lines.len(),
        start: shown.start,
        visible: shown.visible,
        total: matches.len(),
    };
    lines.extend(loading.clone().map(muted_line));
    lines.push(rule_line(row_width));
    lines.extend(detail_rows);
    lines.push(muted_line(t!(commands::POPUP_HINTS).into_owned()));
    render_popup_lines(frame, area, t!(commands::POPUP_TITLE), lines, &popup_rows);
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
