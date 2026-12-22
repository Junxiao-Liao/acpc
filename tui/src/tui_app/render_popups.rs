use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};
use unicode_width::UnicodeWidthStr;

use rust_i18n::t;

use crate::strings::commands;
use crate::tui_app::commands::SlashMatch;
use crate::tui_app::render::truncate_width;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    accent_color, accent_style, border_focus_color, row_focus_bg, surface_bg, text_muted_style,
    text_strong_color,
};
use crate::tui_app::ui_chrome::{HitMap, HitTarget};

pub(crate) fn render_slash_popup(
    frame: &mut Frame<'_>,
    anchor: Rect,
    matches: &[SlashMatch],
    selected: usize,
    hit_map: &mut HitMap,
) {
    let visible = matches.len().min(8);
    let height = visible as u16 + 2;
    if anchor.y < height {
        return;
    }
    let max_width = anchor
        .width
        .min(frame.area().width.saturating_sub(anchor.x));
    let width = max_width.min(72).max(max_width.min(24));
    let popup = Rect::new(anchor.x, anchor.y - height, width, height);
    frame.render_widget(Clear, popup);
    hit_map.mask_rect(popup);

    let focused = selected.min(matches.len().saturating_sub(1));
    let start = focused.saturating_sub(visible.saturating_sub(1));
    let mut lines = Vec::with_capacity(visible);
    let row_width = popup.width.saturating_sub(2) as usize;
    for (offset, cmd) in matches[start..start + visible].iter().enumerate() {
        let abs = start + offset;
        let is_sel = abs == focused;
        let bg = if is_sel { row_focus_bg() } else { surface_bg() };
        let focus = if is_sel {
            crate::tui_app::theme::focus_modifier()
        } else {
            Modifier::empty()
        };
        let marker = if is_sel { "▸ " } else { "  " };
        let alias_badge = cmd
            .matched_alias
            .map(|alias| t!(commands::ALIAS_BADGE, alias = alias).into_owned())
            .unwrap_or_default();
        let name_col = format!("{:<14}", cmd.command.name);
        let desc_width = row_width.saturating_sub(17 + alias_badge.width());
        let description = truncate_width(t!(cmd.command.description_key).as_ref(), desc_width);
        let mut spans = vec![
            Span::styled(
                marker,
                accent_style().bg(bg).add_modifier(Modifier::BOLD | focus),
            ),
            Span::styled(
                name_col,
                Style::default()
                    .fg(if is_sel {
                        accent_color()
                    } else {
                        text_strong_color()
                    })
                    .bg(bg)
                    .add_modifier(if is_sel {
                        Modifier::BOLD | focus
                    } else {
                        Modifier::BOLD
                    }),
            ),
        ];
        if !alias_badge.is_empty() {
            spans.push(Span::styled(
                alias_badge,
                text_muted_style().bg(bg).add_modifier(focus),
            ));
        }
        spans.push(Span::styled(
            description,
            text_muted_style().bg(bg).add_modifier(focus),
        ));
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
            HitTarget::SlashItem(abs),
        );
    }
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

pub(crate) fn render_file_popup(
    frame: &mut Frame<'_>,
    anchor: Rect,
    state: &TuiState,
    hit_map: &mut HitMap,
) {
    if state.file_popup_dismissed.is_some() {
        return;
    }
    let Some(token) = crate::tui_app::file_completion::at_token_at_cursor(
        state.editor.text(),
        state.editor.cursor(),
    ) else {
        return;
    };
    let Some(index) = state.file_index.as_ref() else {
        return;
    };
    let candidates = crate::tui_app::file_completion::match_files(&token.query, index, 8);
    if candidates.is_empty() {
        return;
    }
    let visible = candidates.len().min(8);
    let height = visible as u16 + 2;
    if anchor.y < height {
        return;
    }
    let max_width = anchor
        .width
        .min(frame.area().width.saturating_sub(anchor.x));
    let width = max_width.min(72).max(max_width.min(24));
    let popup = Rect::new(anchor.x, anchor.y - height, width, height);
    frame.render_widget(Clear, popup);
    hit_map.mask_rect(popup);

    let focused = state
        .file_popup_selected
        .min(candidates.len().saturating_sub(1));
    let start = focused.saturating_sub(visible.saturating_sub(1));
    let mut lines = Vec::with_capacity(visible);
    let row_width = popup.width.saturating_sub(2) as usize;
    for (offset, candidate) in candidates[start..start + visible].iter().enumerate() {
        let abs = start + offset;
        let is_sel = abs == focused;
        let bg = if is_sel { row_focus_bg() } else { surface_bg() };
        let focus = if is_sel {
            crate::tui_app::theme::focus_modifier()
        } else {
            Modifier::empty()
        };
        let marker = if is_sel { "▸ " } else { "  " };
        let path_text = truncate_width(&candidate.path, row_width.saturating_sub(2));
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
    }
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
