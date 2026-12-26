use std::borrow::Cow;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use rust_i18n::t;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use acpc_core::workspace_files::WorkspaceFileMatch;

use super::completion_popup::{
    CompletionRowStyle, PopupRows, detail_lines, muted_line, open_popup, popup_width, popup_window,
    render_popup_lines, rule_line,
};
use crate::strings::commands;
use crate::tui_app::file_completion::{
    MOST_FILE_MATCHES, at_token_at_cursor, matching_files, reading_file_names,
    searches_only_some_files,
};
use crate::tui_app::render::pad_width;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{accent_color, text_faint_color, text_strong_color};
use crate::tui_app::ui_chrome::{HitMap, HitTarget};

const MAX_VISIBLE_FILES: usize = 8;

struct FileCandidates<'a> {
    note: Option<Cow<'static, str>>,
    matches: &'a [WorkspaceFileMatch],
}

fn file_candidates(state: &TuiState) -> Option<FileCandidates<'_>> {
    let composer = &state.composer;
    let token = at_token_at_cursor(composer.editor.text(), composer.editor.cursor())?;
    if composer
        .file_popup_dismissed
        .as_ref()
        .is_some_and(|dismissed| dismissed.0 == token.start && dismissed.1 == token.query)
    {
        return None;
    }
    let note = if reading_file_names(composer) {
        Some(t!(commands::FILES_SCANNING))
    } else if searches_only_some_files(composer) {
        Some(t!(commands::FILES_NOT_ALL_SEARCHED))
    } else {
        None
    };
    let matches = matching_files(composer, &token.query);
    (note.is_some() || !matches.is_empty()).then_some(FileCandidates { note, matches })
}

pub(crate) fn render_file_popup(
    frame: &mut Frame<'_>,
    anchor: Rect,
    state: &TuiState,
    hit_map: &mut HitMap,
) {
    let Some(FileCandidates { note, matches }) = file_candidates(state) else {
        return;
    };
    let natural = matches
        .iter()
        .map(|candidate| candidate.path.width() + 6)
        .max()
        .unwrap_or_default()
        .max(t!(commands::FILES_POPUP_HINTS).width() + 2)
        .max(note.as_ref().map_or(0, |note| note.width() + 2));
    let (x, width) = popup_width(frame, anchor, natural);
    let row_width = width.saturating_sub(2) as usize;
    let focused = state
        .composer
        .file_popup_selected
        .min(matches.len().saturating_sub(1));
    let detail_capacity = (anchor.y as usize).saturating_sub(5);
    let shortens_paths = matches
        .iter()
        .any(|candidate| candidate.path.width() > path_width(row_width));
    let detail_rows = matches
        .get(focused)
        .filter(|_| shortens_paths)
        .map_or_default(|candidate| {
            detail_lines(
                std::slice::from_ref(&candidate.path),
                row_width,
                detail_capacity,
            )
        });
    let note_rows = usize::from(note.is_some() && !matches.is_empty());
    let window = popup_window(
        anchor.y,
        matches.len(),
        focused,
        detail_rows.len(),
        MAX_VISIBLE_FILES,
        |_, _| note_rows,
    );
    if anchor.y < window.height {
        return;
    }
    let popup = Rect::new(x, anchor.y - window.height, width, window.height);
    open_popup(frame, popup, hit_map);

    let mut lines = Vec::with_capacity(window.visible);
    for (index, candidate) in matches
        .iter()
        .enumerate()
        .skip(window.start)
        .take(window.visible)
    {
        hit_map.push_target(
            Rect::new(
                popup.x + 1,
                popup.y + 1 + lines.len() as u16,
                popup.width.saturating_sub(2),
                1,
            ),
            HitTarget::FileCompletion(index),
        );
        lines.push(file_row(candidate, index == focused, row_width));
    }
    let drawn = lines.len();
    if let Some(note) = note {
        lines.push(muted_line(pad_width(&note, row_width)));
    }
    let shown = PopupRows {
        drawn,
        start: window.start,
        visible: window.visible,
        total: matches.len(),
    };
    lines.push(rule_line(row_width));
    lines.extend(detail_rows);
    lines.push(muted_line(t!(commands::FILES_POPUP_HINTS).into_owned()));
    let title = if matches.len() < MOST_FILE_MATCHES {
        t!(commands::FILES_POPUP_TITLE)
    } else {
        t!(commands::BEST_FILES_POPUP_TITLE, count = MOST_FILE_MATCHES)
    };
    render_popup_lines(frame, popup, title, lines, &shown);
}

fn path_width(row_width: usize) -> usize {
    row_width.saturating_sub(2)
}

fn file_row(candidate: &WorkspaceFileMatch, selected: bool, row_width: usize) -> Line<'static> {
    let style = CompletionRowStyle::new(selected);
    let color = if selected {
        accent_color()
    } else if candidate.deprioritized {
        text_faint_color()
    } else {
        text_strong_color()
    };
    let modifier = if selected {
        Modifier::BOLD | style.focus
    } else {
        Modifier::empty()
    };
    let spans = vec![
        style.marker_span(),
        Span::styled(
            truncate_path_start(&candidate.path, path_width(row_width)),
            Style::default()
                .fg(color)
                .bg(style.background)
                .add_modifier(modifier),
        ),
    ];
    style.filled_line(spans, row_width)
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
        let ch_width = UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + ch_width + 1 > width {
            break;
        }
        suffix.insert(0, ch);
        used += ch_width;
    }
    format!("…{suffix}")
}
