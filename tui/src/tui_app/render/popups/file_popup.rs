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
use crate::tui_app::file_completion::{at_token_at_cursor, match_files};
use crate::tui_app::render::pad_width;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{accent_color, text_faint_color, text_strong_color};
use crate::tui_app::ui_chrome::{HitMap, HitTarget};

const MAX_VISIBLE_FILES: usize = 8;

struct FileCandidates {
    loading: bool,
    matches: Vec<WorkspaceFileMatch>,
}

fn file_candidates(state: &TuiState) -> Option<FileCandidates> {
    let composer = &state.composer;
    let token = at_token_at_cursor(composer.editor.text(), composer.editor.cursor())?;
    if composer
        .file_popup_dismissed
        .as_ref()
        .is_some_and(|dismissed| dismissed.0 == token.start && dismissed.1 == token.query)
    {
        return None;
    }
    let loading = composer.file_index_loading && composer.file_index.is_none();
    let matches = composer
        .file_index
        .as_ref()
        .map_or_default(|index| match_files(&token.query, index, 8));
    (loading || !matches.is_empty()).then_some(FileCandidates { loading, matches })
}

pub(crate) fn render_file_popup(
    frame: &mut Frame<'_>,
    anchor: Rect,
    state: &TuiState,
    hit_map: &mut HitMap,
) {
    let Some(FileCandidates { loading, matches }) = file_candidates(state) else {
        return;
    };
    let natural = matches
        .iter()
        .map(|candidate| candidate.path.width() + 6)
        .max()
        .unwrap_or_default()
        .max(t!(commands::FILES_POPUP_HINTS).width() + 2);
    let (x, width) = popup_width(frame, anchor, natural);
    let row_width = width.saturating_sub(2) as usize;
    let focused = state
        .composer
        .file_popup_selected
        .min(matches.len().saturating_sub(1));
    let detail_capacity = (anchor.y as usize).saturating_sub(5);
    let detail_rows = matches.get(focused).map_or_default(|candidate| {
        detail_lines(
            std::slice::from_ref(&candidate.path),
            row_width,
            detail_capacity,
        )
    });
    let loading_rows = usize::from(loading && !matches.is_empty());
    let window = popup_window(
        anchor.y,
        matches.len(),
        focused,
        detail_rows.len(),
        MAX_VISIBLE_FILES,
        |_, _| loading_rows,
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
    if loading {
        lines.push(muted_line(pad_width(
            t!(commands::FILES_SCANNING).as_ref(),
            row_width,
        )));
    }
    let shown = PopupRows {
        drawn: lines.len(),
        start: window.start,
        visible: window.visible,
        total: matches.len(),
    };
    lines.push(rule_line(row_width));
    lines.extend(detail_rows);
    lines.push(muted_line(t!(commands::FILES_POPUP_HINTS).into_owned()));
    render_popup_lines(frame, popup, t!(commands::FILES_POPUP_TITLE), lines, &shown);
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
            truncate_path_start(&candidate.path, row_width.saturating_sub(2)),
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
