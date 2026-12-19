use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use crate::tui_app::form_state::{QuestionFocus, QuestionForm, QuestionItem, QuestionKind};
use crate::tui_app::markdown::wrap_source_plain;
use crate::tui_app::theme::{
    ThemeId, accent_color, accent_style, active_theme, ok_style, row_focus_bg, surface_bg,
    text_color, text_muted_color, text_muted_style, text_strong_style, warn_style,
};
use crate::tui_app::ui_chrome::{HitMap, HitTarget, button_span};

pub(super) fn question_kind_badge(kind: &QuestionKind) -> &'static str {
    match kind {
        QuestionKind::SingleChoice { .. } => "Single choice",
        QuestionKind::MultiChoice { .. } => "Multiple choice",
        QuestionKind::Text(_) => "Text answer",
        QuestionKind::Number { .. } => "Number answer",
        QuestionKind::Boolean(_) => "Yes or no",
    }
}

pub(super) fn question_focus_bg() -> Color {
    match active_theme() {
        ThemeId::Light | ThemeId::Dark => row_focus_bg(),
        _ => Color::DarkGray,
    }
}

pub(super) fn padded_line(
    mut spans: Vec<Span<'static>>,
    width: usize,
    bg: Color,
    pad: bool,
) -> Line<'static> {
    let used: usize = spans.iter().map(|span| span.content.as_ref().width()).sum();
    if pad && used < width {
        spans.push(Span::styled(
            " ".repeat(width - used),
            Style::default().bg(bg),
        ));
    }
    Line::from(spans)
}

pub(super) fn push_other_row(
    lines: &mut Vec<(Line<'static>, Option<HitTarget>)>,
    item: &QuestionItem,
    focus: QuestionFocus,
    other_idx: usize,
    placeholder: &str,
    w: usize,
) -> Option<(u16, usize)> {
    let focused = focus == QuestionFocus::Other
        || (focus == QuestionFocus::Options && item.cursor == other_idx);
    let editing = focus == QuestionFocus::Other;
    let row_idx = lines.len();
    let prefix = format!(
        "  {} [{}] Other: ",
        if focused { "▸" } else { " " },
        other_idx + 1
    );
    let prefix_w = prefix.width();
    let field_w = w.saturating_sub(prefix_w + 2).max(10);
    let bg = if focused {
        question_focus_bg()
    } else {
        surface_bg()
    };
    let mut spans = vec![Span::styled(
        prefix,
        if focused {
            accent_style().bg(bg).add_modifier(Modifier::BOLD)
        } else {
            text_muted_style()
        },
    )];
    spans.extend(
        item.other_input
            .render_spans(editing, placeholder, false, field_w, bg),
    );
    lines.push((
        padded_line(spans, w, bg, focused),
        Some(HitTarget::FormOption(other_idx)),
    ));
    editing.then(|| {
        (
            (prefix_w + item.other_input.cursor_visual_col(field_w)) as u16,
            row_idx,
        )
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn push_option_lines(
    lines: &mut Vec<(Line<'static>, Option<HitTarget>)>,
    idx: usize,
    glyph: &str,
    label: &str,
    description: Option<&str>,
    focused: bool,
    picked: bool,
    w: usize,
) {
    let bg = if focused {
        question_focus_bg()
    } else {
        surface_bg()
    };
    let marker = if focused { "▸" } else { " " };
    let num = if idx < 9 {
        format!("[{}] ", idx + 1)
    } else {
        "    ".to_owned()
    };
    let lead = format!("  {marker} {num}{glyph} ");
    let lead_w = lead.width();
    let label_style = if focused {
        accent_style().bg(bg).add_modifier(Modifier::BOLD)
    } else if picked {
        ok_style().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(text_color())
    };
    let wrapped = wrap_source_plain(label, w.saturating_sub(lead_w + 2).max(12));
    for (line_idx, chunk) in wrapped.into_iter().enumerate() {
        let prefix = if line_idx == 0 {
            lead.clone()
        } else {
            " ".repeat(lead_w)
        };
        let mut spans = vec![
            Span::styled(
                prefix,
                if focused {
                    accent_style().bg(bg)
                } else {
                    text_muted_style()
                },
            ),
            Span::styled(chunk, label_style),
        ];
        if focused {
            let used: usize = spans.iter().map(|s| s.content.as_ref().width()).sum();
            if used < w {
                spans.push(Span::styled(" ".repeat(w - used), Style::default().bg(bg)));
            }
        }
        lines.push((Line::from(spans), Some(HitTarget::FormOption(idx))));
    }
    if let Some(desc) = description.filter(|d| !d.trim().is_empty()) {
        let indent = " ".repeat(lead_w);
        for chunk in wrap_source_plain(desc, w.saturating_sub(lead_w + 2).max(12)) {
            lines.push((
                Line::from(vec![
                    Span::raw(indent.clone()),
                    Span::styled(chunk, Style::default().fg(text_muted_color())),
                ]),
                Some(HitTarget::FormOption(idx)),
            ));
        }
    }
}

pub(super) fn render_review_body(
    frame: &mut Frame<'_>,
    area: Rect,
    qform: &QuestionForm,
    w: usize,
    hit_map: &mut HitMap,
) {
    let mut lines: Vec<(Line<'static>, Option<HitTarget>)> = Vec::new();
    let unanswered = qform
        .items
        .iter()
        .filter(|item| !item.is_answered())
        .count();
    lines.push((
        Line::from(Span::styled(
            "  Review answers",
            text_strong_style().add_modifier(Modifier::BOLD),
        )),
        None,
    ));
    if unanswered > 0 {
        lines.push((
            Line::from(Span::styled(
                format!("  {unanswered} question(s) still unanswered."),
                warn_style(),
            )),
            None,
        ));
    }
    lines.push((Line::raw(""), None));
    for (idx, item) in qform.items.iter().enumerate() {
        let summary = format!("  Q{}: {} → {}", idx + 1, item.label, item.summary_text());
        let focused = qform.review_selected == idx;
        for chunk in wrap_source_plain(&summary, w.saturating_sub(2).max(12)) {
            let style = if focused {
                accent_style().add_modifier(Modifier::BOLD)
            } else {
                text_muted_style()
            };
            lines.push((
                Line::from(Span::styled(chunk, style)),
                Some(HitTarget::FormTab(idx)),
            ));
        }
    }
    lines.push((Line::raw(""), None));
    let actions = [
        ("Submit answers", HitTarget::FormSubmit, accent_color()),
        ("Decline", HitTarget::FormDecline, text_muted_color()),
        ("Cancel", HitTarget::FormCancel, text_muted_color()),
    ];
    let action_lines: Vec<(Line<'static>, Option<HitTarget>)> = actions
        .into_iter()
        .enumerate()
        .map(|(idx, (label, target, color))| {
            let focused = qform.review_selected == qform.items.len() + idx;
            let btn = button_span(label, focused, color);
            (Line::from(vec![Span::raw("  "), btn]), Some(target))
        })
        .collect();
    let view_h = area.height as usize;
    let footer_h = action_lines.len().min(view_h);
    let summary_budget = view_h.saturating_sub(footer_h);
    let mut display: Vec<(Line<'static>, Option<HitTarget>)> =
        lines.into_iter().take(summary_budget).collect();
    display.extend(action_lines.into_iter().take(footer_h));
    let mut rendered = Vec::with_capacity(display.len());
    for (offset, (line, target)) in display.into_iter().enumerate() {
        if let Some(hit) = target {
            hit_map.push_target(
                Rect::new(area.x, area.y + offset as u16, area.width, 1),
                hit,
            );
        }
        rendered.push(line);
    }
    frame.render_widget(Paragraph::new(rendered), area);
}
