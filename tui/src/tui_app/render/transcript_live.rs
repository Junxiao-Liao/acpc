use ratatui::style::{Modifier, Style};
use ratatui::text::Span;
use rust_i18n::t;

use super::transcript_blocks::{assistant_actor_line, end_compact_rows, thought_body_lines};
use crate::strings::app;
use crate::tui_app::markdown::render_markdown_wrapped;
use crate::tui_app::selection::RenderedLine;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::text_faint_color;
use crate::tui_app::transcript_folds::line_count_label;

pub(super) fn append_streaming(
    state: &TuiState,
    wrap_width: usize,
    lines: &mut Vec<RenderedLine>,
    code_blocks: &mut Vec<String>,
) {
    let stream_actor = state
        .streaming
        .streaming_actor
        .clone()
        .or_else(|| crate::tui_app::worker_display::active_actor_label(state));
    if !state.streaming.streaming_thought.is_empty() {
        append_live_thought(state, lines, wrap_width, stream_actor.as_deref());
    }
    if !state.streaming.streaming_assistant.is_empty() {
        append_live_assistant(
            lines,
            code_blocks,
            wrap_width,
            &state.streaming.streaming_assistant,
            stream_actor.as_deref(),
        );
    }
}

fn append_live_thought(
    state: &TuiState,
    lines: &mut Vec<RenderedLine>,
    wrap_width: usize,
    actor: Option<&str>,
) {
    let text = &state.streaming.streaming_thought;
    let expanded = state.streaming.full_detail || state.streaming.streaming_thought_expanded;
    let label = match actor.filter(|actor| state.delegates_work() && !actor.is_empty()) {
        Some(actor) => t!(app::THINKING_STREAMING_ACTOR, actor = actor),
        None => t!(app::THINKING_STREAMING),
    };
    let (disclosure, label) = if expanded {
        ("▾", label.into_owned())
    } else {
        let size = line_count_label(text.lines().count().max(1));
        ("▸", format!("{label} ({size})"))
    };
    lines.push(
        RenderedLine::from_styled_spans(
            4,
            vec![
                Span::styled(
                    format!("  {disclosure} "),
                    Style::default().fg(text_faint_color()),
                ),
                Span::styled(
                    label,
                    Style::default()
                        .fg(text_faint_color())
                        .add_modifier(Modifier::ITALIC),
                ),
            ],
            None,
        )
        .with_streaming_thought(),
    );
    if expanded {
        lines.extend(thought_body_lines(text, wrap_width));
    }
}

fn append_live_assistant(
    lines: &mut Vec<RenderedLine>,
    code_blocks: &mut Vec<String>,
    wrap_width: usize,
    text: &str,
    actor: Option<&str>,
) {
    end_compact_rows(lines);
    lines.extend(
        actor
            .filter(|actor| !actor.is_empty())
            .map(assistant_actor_line),
    );
    let offset = code_blocks.len();
    let mut md = render_markdown_wrapped(text, wrap_width);
    for rendered in &mut md.lines {
        if let Some(block_idx) = rendered.copy_block.as_mut() {
            *block_idx += offset;
        }
    }
    code_blocks.extend(md.code_blocks);
    lines.extend(md.lines);
}
