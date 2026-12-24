use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use super::transcript_live::{concise_detail_indices, diff_detail_lines};
use crate::strings::app;
use crate::tui_app::markdown::{render_markdown_wrapped, wrap_source_plain};
use crate::tui_app::selection::RenderedLine;
use crate::tui_app::state::{TranscriptItem, TuiState};
use crate::tui_app::theme::{
    accent_style, err_color, ok_color, text_faint_color, text_muted_style, tool_color, user_color,
    warn_color,
};

pub(crate) fn wrap_block(
    item: &TranscriptItem,
    wrap_width: usize,
    state: &TuiState,
) -> (Vec<RenderedLine>, Vec<String>) {
    let full_detail = state.streaming.full_detail;
    let mut lines: Vec<RenderedLine> = Vec::new();
    let mut code_blocks: Vec<String> = Vec::new();
    match item {
        TranscriptItem::User(text) => {
            for (line_idx, raw) in text.lines().enumerate() {
                let chunks = wrap_source_plain(raw, wrap_width.saturating_sub(2).max(8));
                for (chunk_idx, chunk) in chunks.into_iter().enumerate() {
                    let prefix = if line_idx == 0 && chunk_idx == 0 {
                        "› "
                    } else {
                        "  "
                    };
                    let line = Line::from(vec![
                        Span::styled(prefix, accent_style().add_modifier(Modifier::BOLD)),
                        Span::styled(
                            chunk.clone(),
                            Style::default()
                                .fg(user_color())
                                .add_modifier(Modifier::BOLD),
                        ),
                    ]);
                    lines.push(RenderedLine::plain(
                        line,
                        chunk,
                        2,
                        (chunk_idx > 0).then_some(""),
                    ));
                }
            }
            lines.push(RenderedLine::empty());
        }
        TranscriptItem::Thought { text, actor } => {
            let actor = actor
                .as_deref()
                .filter(|actor| state.session.orchestration.is_some() && !actor.is_empty());
            let label = match actor {
                Some(actor) => t!(app::THINKING_ACTOR, actor = actor).into_owned(),
                None => t!(app::THINKING).into_owned(),
            };
            lines.push(RenderedLine::from_styled_spans(
                4,
                vec![
                    Span::styled("  ▾ ", Style::default().fg(text_faint_color())),
                    Span::styled(
                        label,
                        Style::default()
                            .fg(text_faint_color())
                            .add_modifier(Modifier::ITALIC),
                    ),
                ],
                None,
            ));
            for raw in text.lines() {
                let chunks = wrap_source_plain(raw, wrap_width.saturating_sub(4).max(8));
                for (idx, chunk) in chunks.into_iter().enumerate() {
                    lines.push(RenderedLine::from_styled_spans(
                        4,
                        vec![
                            Span::styled("  │ ", Style::default().fg(text_faint_color())),
                            Span::styled(
                                chunk,
                                text_muted_style().add_modifier(Modifier::ITALIC),
                            ),
                        ],
                        (idx > 0).then_some(""),
                    ));
                }
            }
            lines.push(RenderedLine::empty());
        }
        TranscriptItem::Assistant { text, actor } => {
            if let Some(actor) = actor.as_deref().filter(|a| !a.is_empty()) {
                lines.push(RenderedLine::from_styled_spans(
                    2,
                    vec![
                        Span::styled("  ", Style::default().fg(text_faint_color())),
                        Span::styled(actor.to_owned(), Style::default().fg(text_faint_color())),
                    ],
                    None,
                ));
            }
            let mut md = render_markdown_wrapped(text, wrap_width);
            code_blocks.append(&mut md.code_blocks);
            lines.extend(md.lines);
            lines.push(RenderedLine::empty());
        }
        TranscriptItem::Tool {
            call_id,
            title,
            status,
            actor,
            input,
            output,
            exit_code,
            command,
            target,
            locations,
            diffs,
            ..
        } => {
            let expanded = full_detail || state.streaming.expanded_tool_cards.contains(call_id);
            let focused = state.streaming.focused_tool_card.as_deref() == Some(call_id.as_str());
            let (glyph, color) = match status.as_str() {
                "completed" | "done" | "ok" => ("✓", ok_color()),
                "failed" | "error" => ("×", err_color()),
                "cancelled" => ("⊘", warn_color()),
                "waiting" | "pending" | "queued" | "paused" => {
                    ("◌", crate::tui_app::theme::text_muted_color())
                }
                _ => ("●", tool_color()),
            };
            let display = tool_display_text(title, command.as_deref(), target.as_deref(), locations);
            let status_label = match exit_code {
                Some(code) => t!(app::EXIT_CODE, code = code).into_owned(),
                None => status.clone(),
            };
            let actor_label = actor
                .as_deref()
                .filter(|actor| state.session.orchestration.is_some() && !actor.is_empty());
            append_tool_header(
                &mut lines,
                wrap_width,
                glyph,
                color,
                &display,
                &status_label,
                actor_label,
                call_id,
                focused,
            );
            let detail_lines = tool_detail_lines(input.as_deref(), output, diffs, expanded);
            let visible_indices = if expanded {
                (0..detail_lines.len()).collect()
            } else {
                concise_detail_indices(&detail_lines, status)
            };
            let detail_width = wrap_width.saturating_sub(4).max(8);
            for index in &visible_indices {
                let detail = &detail_lines[*index];
                for (chunk_index, chunk) in wrap_source_plain(&detail.text, detail_width).into_iter().enumerate() {
                    let style = match detail.kind {
                        ToolLineKind::Input => Style::default().fg(text_faint_color()),
                        ToolLineKind::Output => text_muted_style(),
                        ToolLineKind::DiffMeta => Style::default().fg(text_faint_color()),
                        ToolLineKind::DiffAdd => Style::default().fg(ok_color()),
                        ToolLineKind::DiffRemove => Style::default().fg(err_color()),
                    };
                    lines.push(RenderedLine::from_styled_spans(
                        4,
                        vec![
                            Span::styled("  │ ", Style::default().fg(text_faint_color())),
                            Span::styled(chunk, style),
                        ],
                        (chunk_index > 0).then_some(""),
                    ));
                }
            }
            let hidden_input = if expanded {
                0
            } else {
                input
                    .as_deref()
                    .filter(|input| !input.trim().is_empty())
                    .map(|input| input.lines().count())
                    .unwrap_or(0)
            };
            let hidden = detail_lines
                .len()
                .saturating_sub(visible_indices.len())
                .saturating_add(hidden_input);
            if hidden > 0 && !expanded {
                let label = t!(app::TOOL_MORE_LINES, count = hidden).into_owned();
                lines.push(
                    RenderedLine::from_styled_spans(
                        4,
                        vec![
                            Span::styled("  ▸ ", Style::default().fg(text_faint_color())),
                            Span::styled(label, Style::default().fg(text_faint_color())),
                        ],
                        None,
                    )
                    .with_tool_card_key(call_id),
                );
            } else if expanded && detail_lines.len() > 5 && !full_detail {
                let label = t!(app::TOOL_FEWER_LINES).into_owned();
                lines.push(
                    RenderedLine::from_styled_spans(
                        4,
                        vec![
                            Span::styled("  ▾ ", Style::default().fg(text_faint_color())),
                            Span::styled(label, Style::default().fg(text_faint_color())),
                        ],
                        None,
                    )
                    .with_tool_card_key(call_id),
                );
            }
        }
        TranscriptItem::WorkerAnchor(_) => {}
        TranscriptItem::System(text) => {
            let clean = crate::tui_app::text_sanitize::sanitize_terminal_text(text);
            let body_w = wrap_width.saturating_sub(4).max(8);
            for (li, raw_line) in clean.lines().enumerate() {
                for (ri, wrapped) in wrap_source_plain(raw_line, body_w).into_iter().enumerate() {
                    let prefix = if li == 0 && ri == 0 { "  · " } else { "    " };
                    lines.push(RenderedLine::plain(
                        Line::from(vec![
                            Span::styled(prefix, Style::default().fg(text_faint_color())),
                            Span::styled(wrapped.clone(), text_muted_style()),
                        ]),
                        wrapped,
                        4,
                        None,
                    ));
                }
            }
            lines.push(RenderedLine::empty());
        }
    }
    (lines, code_blocks)
}

#[derive(Clone, Copy)]
pub(super) enum ToolLineKind {
    Input,
    Output,
    DiffMeta,
    DiffAdd,
    DiffRemove,
}

pub(super) struct ToolLine {
    pub(super) text: String,
    pub(super) kind: ToolLineKind,
}

fn tool_display_text(
    title: &str,
    command: Option<&str>,
    target: Option<&str>,
    locations: &[String],
) -> String {
    if let Some(command) = command.filter(|command| !command.trim().is_empty()) {
        return format!(
            "$ {}",
            crate::tui_app::text_sanitize::sanitize_terminal_text(command)
        );
    }
    let clean_title = crate::tui_app::text_sanitize::sanitize_single_line(title);
    if let Some(target) = target.filter(|target| !target.trim().is_empty()) {
        return format!(
            "{clean_title} {}",
            crate::tui_app::text_sanitize::sanitize_terminal_text(target)
        );
    }
    if let Some(location) = locations.first().filter(|location| !location.trim().is_empty()) {
        return format!("{clean_title} {location}");
    }
    clean_title
}

fn append_tool_header(
    lines: &mut Vec<RenderedLine>,
    wrap_width: usize,
    glyph: &str,
    color: ratatui::style::Color,
    display: &str,
    status_label: &str,
    actor: Option<&str>,
    call_id: &str,
    focused: bool,
) {
    let suffix = match actor {
        Some(actor) => format!("  {status_label} · {actor}"),
        None => format!("  {status_label}"),
    };
    let display_style = if focused {
        accent_style().add_modifier(Modifier::BOLD)
    } else {
        text_muted_style()
    };
    let body_width = wrap_width.saturating_sub(4).max(8);
    let first_width = body_width.saturating_sub(suffix.width()).max(8);
    let raw_lines: Vec<&str> = if display.is_empty() {
        vec![""]
    } else {
        display.lines().collect()
    };
    let mut first_line = true;
    for raw in raw_lines {
        let width = if first_line { first_width } else { body_width };
        let chunks = wrap_source_plain(raw, width);
        for (chunk_index, chunk) in chunks.into_iter().enumerate() {
            if first_line && chunk_index == 0 {
                lines.push(
                    RenderedLine::from_styled_spans(
                        4,
                        vec![
                            Span::styled(format!("  {glyph} "), Style::default().fg(color)),
                            Span::styled(chunk, display_style),
                            Span::styled(suffix.clone(), Style::default().fg(text_faint_color())),
                        ],
                        None,
                    )
                    .with_tool_card_key(call_id),
                );
            } else {
                lines.push(
                    RenderedLine::from_styled_spans(
                        4,
                        vec![
                            Span::styled("    ", Style::default().fg(text_faint_color())),
                            Span::styled(chunk, display_style),
                        ],
                        (chunk_index > 0).then_some(""),
                    )
                    .with_tool_card_key(call_id),
                );
            }
        }
        first_line = false;
    }
}

fn tool_detail_lines(
    input: Option<&str>,
    output: &str,
    diffs: &[crate::tui_app::state::ToolDiff],
    expanded: bool,
) -> Vec<ToolLine> {
    let mut lines = Vec::new();
    if expanded
        && let Some(input) = input.filter(|input| !input.trim().is_empty())
    {
        for line in input.lines() {
            lines.push(ToolLine {
                text: crate::tui_app::text_sanitize::sanitize_terminal_text(line),
                kind: ToolLineKind::Input,
            });
        }
    }
    let output = crate::tui_app::text_sanitize::sanitize_terminal_text(output);
    for line in output.lines() {
        lines.push(ToolLine {
            text: line.to_owned(),
            kind: ToolLineKind::Output,
        });
    }
    for diff in diffs {
        lines.extend(diff_detail_lines(diff));
    }
    while lines.last().is_some_and(|line| line.text.trim().is_empty()) {
        lines.pop();
    }
    lines
}

