use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use crate::tui_app::form_state::{
    FormLayout, FormState, QuestionFocus, QuestionForm, QuestionItem, QuestionKind,
};
use crate::tui_app::markdown::wrap_source_plain;
use crate::tui_app::render_form_fields::{render_compact_fields_dock, render_raw_json_dock};
use crate::tui_app::theme::{
    accent_color, accent_style, err_style, ok_color, ok_style, row_focus_bg, surface_bg,
    text_color, text_faint_color, text_muted_color, text_muted_style, text_strong_style,
    warn_style,
};
use crate::tui_app::ui_chrome::{HitMap, HitTarget, button_span, render_dock_chrome};

pub fn render_form_dock(frame: &mut Frame<'_>, area: Rect, form: &FormState, hit_map: &mut HitMap) {
    match &form.layout {
        FormLayout::Questions(qform) => render_question_dock(frame, area, form, qform, hit_map),
        FormLayout::RawJson => render_raw_json_dock(frame, area, form, hit_map),
        FormLayout::CompactFields => render_compact_fields_dock(frame, area, form, hit_map),
    }
}

fn render_question_dock(
    frame: &mut Frame<'_>,
    area: Rect,
    form: &FormState,
    qform: &QuestionForm,
    hit_map: &mut HitMap,
) {
    let max_h = ((area.height as usize) * 2 / 3).clamp(10, 26) as u16;
    let footer = if qform.is_editing_text() {
        "Enter confirm · Tab options · Esc back · Ctrl+F hide"
    } else if qform.is_in_review() {
        "↑↓ choose · Enter confirm · ←/Shift+Tab back · Ctrl+F hide · Esc cancel"
    } else if qform.hide_submit_tab() {
        "↑↓ move · 1-9 pick · Enter submit · Ctrl+F hide · Esc cancel"
    } else {
        "Tab/←→ tabs · ↑↓ move · 1-9 pick · n note · Enter next · Ctrl+F hide · Esc cancel"
    };
    let inner = render_dock_chrome(frame, area, max_h, "Questions", footer, hit_map);
    if inner.height < 4 || inner.width < 16 {
        return;
    }
    let w = inner.width as usize;
    let mut y = inner.y;
    let bottom = inner.y.saturating_add(inner.height);

    if !qform.hide_submit_tab() {
        render_question_tabs(frame, Rect::new(inner.x, y, inner.width, 1), qform, hit_map);
        y = y.saturating_add(1);
    }

    if !form.message.trim().is_empty() && y < bottom {
        let text: String = form.message.chars().take(w.saturating_sub(4)).collect();
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                format!("  {text}"),
                Style::default().fg(text_faint_color()),
            ))),
            Rect::new(inner.x, y, inner.width, 1),
        );
        y = y.saturating_add(1);
    }

    if !form.error.is_empty() && y < bottom {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                format!("  {}", form.error),
                err_style(),
            ))),
            Rect::new(inner.x, y, inner.width, 1),
        );
        y = y.saturating_add(1);
    }

    let body = Rect::new(inner.x, y, inner.width, bottom.saturating_sub(y));
    if body.height == 0 {
        return;
    }
    if qform.is_in_review() {
        render_review_body(frame, body, qform, w, hit_map);
    } else if let Some(item) = qform.current_item() {
        render_question_body(frame, body, item, qform.focus, w, hit_map);
    }
}

fn render_question_tabs(
    frame: &mut Frame<'_>,
    area: Rect,
    qform: &QuestionForm,
    hit_map: &mut HitMap,
) {
    let mut spans = vec![Span::raw(" ")];
    let mut col = area.x + 1;
    let max_x = area.x.saturating_add(area.width);
    for (idx, item) in qform.items.iter().enumerate() {
        let active = idx == qform.current;
        let mark = if item.is_answered() { "[✓]" } else { "[ ]" };
        let label = format!(" {mark} Q{} ", idx + 1);
        let lw = label.width() as u16;
        if col.saturating_add(lw) > max_x {
            break;
        }
        let style = tab_style(active, item.is_answered());
        hit_map.push_target(Rect::new(col, area.y, lw, 1), HitTarget::FormTab(idx));
        spans.push(Span::styled(label, style));
        spans.push(Span::raw(" "));
        col = col.saturating_add(lw + 1);
    }
    let submit_idx = qform.items.len();
    let submit_label = " ✓ Submit ";
    let sw = submit_label.width() as u16;
    if col.saturating_add(sw) <= max_x {
        let active = qform.is_in_review();
        let all_answered = qform.items.iter().all(QuestionItem::is_answered);
        hit_map.push_target(
            Rect::new(col, area.y, sw, 1),
            HitTarget::FormTab(submit_idx),
        );
        spans.push(Span::styled(submit_label, tab_style(active, all_answered)));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn tab_style(active: bool, done: bool) -> Style {
    if active {
        Style::default()
            .fg(crate::tui_app::theme::on_accent_color())
            .bg(accent_color())
            .add_modifier(Modifier::BOLD)
    } else if done {
        Style::default().fg(ok_color()).bg(surface_bg())
    } else {
        text_muted_style().bg(surface_bg())
    }
}

fn render_question_body(
    frame: &mut Frame<'_>,
    area: Rect,
    item: &QuestionItem,
    focus: QuestionFocus,
    w: usize,
    hit_map: &mut HitMap,
) {
    let mut lines: Vec<(Line<'static>, Option<HitTarget>)> = Vec::new();
    let req = if item.required { " *" } else { "" };
    let title_text = format!("{}{req}", item.label);
    for chunk in wrap_source_plain(&title_text, w.saturating_sub(4).max(12)) {
        lines.push((
            Line::from(Span::styled(
                format!("  {chunk}"),
                text_strong_style().add_modifier(Modifier::BOLD),
            )),
            None,
        ));
    }
    if let Some(desc) = &item.description {
        for chunk in wrap_source_plain(desc, w.saturating_sub(4).max(12)) {
            lines.push((
                Line::from(Span::styled(format!("  {chunk}"), text_muted_style())),
                None,
            ));
        }
    }
    lines.push((Line::raw(""), None));

    let mut cursor_pos: Option<(u16, usize)> = None;
    match &item.kind {
        QuestionKind::SingleChoice { options, chosen } => {
            for (idx, opt) in options.iter().enumerate() {
                let focused = focus == QuestionFocus::Options && item.cursor == idx;
                let picked = *chosen == Some(idx);
                let glyph = if picked { "(x)" } else { "( )" };
                push_option_lines(
                    &mut lines,
                    idx,
                    glyph,
                    opt.label.as_str(),
                    opt.description.as_deref(),
                    focused,
                    picked,
                    w,
                );
            }
            if let Some(other_idx) = item.other_row_index() {
                cursor_pos = push_other_row(
                    &mut lines,
                    item,
                    focus,
                    other_idx,
                    "type custom answer...",
                    w,
                );
            }
        }
        QuestionKind::MultiChoice { options, checked } => {
            for (idx, opt) in options.iter().enumerate() {
                let focused = focus == QuestionFocus::Options && item.cursor == idx;
                let picked = checked.get(idx).copied().unwrap_or(false);
                let glyph = if picked { "[x]" } else { "[ ]" };
                push_option_lines(
                    &mut lines,
                    idx,
                    glyph,
                    opt.label.as_str(),
                    opt.description.as_deref(),
                    focused,
                    picked,
                    w,
                );
            }
            if let Some(other_idx) = item.other_row_index() {
                cursor_pos = push_other_row(
                    &mut lines,
                    item,
                    focus,
                    other_idx,
                    "add custom option...",
                    w,
                );
            }
            if let Some(done_idx) = item.done_row_index() {
                let focused = focus == QuestionFocus::Options && item.cursor == done_idx;
                let btn = button_span("Next →", focused, accent_color());
                lines.push((
                    Line::from(vec![Span::raw("  "), btn]),
                    Some(HitTarget::FormOption(done_idx)),
                ));
            }
        }
        QuestionKind::Text(input) | QuestionKind::Number { text: input, .. } => {
            let editing = focus == QuestionFocus::Options;
            let row_idx = lines.len();
            let prefix = "  ▸ ";
            let field_w = w.saturating_sub(6).max(10);
            let bg = if editing {
                row_focus_bg()
            } else {
                surface_bg()
            };
            let mut spans = vec![Span::styled(prefix, accent_style().bg(bg))];
            spans.extend(input.render_spans(editing, "type answer...", false, field_w, bg));
            lines.push((Line::from(spans), None));
            if editing {
                cursor_pos = Some(((4 + input.cursor_visual_col(field_w)) as u16, row_idx));
            }
        }
        QuestionKind::Boolean(val) => {
            let focused = focus == QuestionFocus::Options;
            let label = if *val {
                "[x] Yes (true)"
            } else {
                "[ ] No (false)"
            };
            lines.push((
                Line::from(Span::styled(
                    format!("  {} {label}", if focused { "▸" } else { " " }),
                    if focused {
                        accent_style().add_modifier(Modifier::BOLD)
                    } else {
                        text_strong_style()
                    },
                )),
                Some(HitTarget::FormOption(0)),
            ));
        }
    }

    {
        lines.push((Line::raw(""), None));
        let editing = focus == QuestionFocus::Note;
        let row_idx = lines.len();
        let prefix = if editing {
            "  ▸ Note: "
        } else {
            "    Note: "
        };
        let prefix_w = prefix.width();
        let field_w = w.saturating_sub(prefix_w + 2).max(10);
        let bg = if editing {
            row_focus_bg()
        } else {
            surface_bg()
        };
        let mut spans = vec![Span::styled(
            prefix,
            if editing {
                accent_style().bg(bg).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(text_faint_color())
            },
        )];
        spans.extend(item.note_input.render_spans(
            editing,
            "press n to add an optional note...",
            false,
            field_w,
            bg,
        ));
        lines.push((Line::from(spans), Some(HitTarget::FormNote)));
        if editing {
            cursor_pos = Some((
                (prefix_w + item.note_input.cursor_visual_col(field_w)) as u16,
                row_idx,
            ));
        }
    }

    let view_h = area.height as usize;
    let focus_line = cursor_pos
        .map(|(_, row)| row)
        .or_else(|| {
            lines.iter().position(|(_, target)| {
                matches!(target, Some(HitTarget::FormOption(idx)) if *idx == item.cursor)
            })
        })
        .unwrap_or(0);
    let max_scroll = lines.len().saturating_sub(view_h);
    let scroll = focus_line
        .saturating_sub(view_h.saturating_sub(2))
        .min(max_scroll);

    let mut rendered = Vec::with_capacity(view_h);
    for (offset, (line, target)) in lines.into_iter().skip(scroll).take(view_h).enumerate() {
        if let Some(hit) = target {
            hit_map.push_target(
                Rect::new(area.x, area.y + offset as u16, area.width, 1),
                hit,
            );
        }
        rendered.push(line);
    }
    frame.render_widget(Paragraph::new(rendered), area);
    if let Some((cx, row)) = cursor_pos
        && row >= scroll
        && row < scroll + view_h
    {
        let abs_x = area.x.saturating_add(cx);
        let abs_y = area.y + (row - scroll) as u16;
        if abs_x < area.x.saturating_add(area.width) {
            frame.set_cursor_position((abs_x, abs_y));
        }
    }
}

fn push_other_row(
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
        row_focus_bg()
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
    lines.push((Line::from(spans), Some(HitTarget::FormOption(other_idx))));
    editing.then(|| {
        (
            (prefix_w + item.other_input.cursor_visual_col(field_w)) as u16,
            row_idx,
        )
    })
}

#[allow(clippy::too_many_arguments)]
fn push_option_lines(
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
        row_focus_bg()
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

fn render_review_body(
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
