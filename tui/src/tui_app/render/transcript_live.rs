use ratatui::style::{Modifier, Style};
use ratatui::text::Span;
use rust_i18n::t;

use super::transcript_blocks::{assistant_actor_line, end_compact_rows, thought_body_lines};
use crate::strings::app;
use crate::tui_app::markdown::{finished_markdown_len, render_markdown_wrapped};
use crate::tui_app::selection::RenderedLine;
use crate::tui_app::state::{SettledRows, TranscriptCache, TuiState};
use crate::tui_app::theme::text_faint_color;
use crate::tui_app::transcript_folds::line_count_label;

pub(super) fn append_streaming(state: &TuiState, wrap_width: usize, cache: &mut TranscriptCache) {
    let stream_actor = state
        .streaming
        .streaming_actor
        .clone()
        .or_else(|| crate::tui_app::worker_display::active_actor_label(state));
    let has_thought = !state.streaming.streaming_thought.is_empty();
    if has_thought {
        append_live_thought(state, &mut cache.lines, wrap_width, stream_actor.as_deref());
    }
    let answer = &state.streaming.streaming_assistant;
    if answer.is_empty() {
        return;
    }
    if cache.settled.streamed_len == 0 {
        append_live_heading(&mut cache.lines, stream_actor.as_deref());
    }
    if !has_thought {
        settle_finished_blocks(answer, wrap_width, cache);
    }
    let unfinished = answer.get(cache.settled.streamed_len..).unwrap_or_default();
    append_live_markdown(unfinished, wrap_width, cache);
}

fn settle_finished_blocks(answer: &str, wrap_width: usize, cache: &mut TranscriptCache) {
    let streamed_len = cache.settled.streamed_len;
    let finished_len = answer.get(streamed_len..).map_or(0, finished_markdown_len);
    if finished_len == 0 {
        return;
    }
    let finished_end = streamed_len + finished_len;
    let finished = answer.get(streamed_len..finished_end).unwrap_or_default();
    append_live_markdown(finished, wrap_width, cache);
    cache.settled = SettledRows {
        lines: cache.lines.len(),
        code_blocks: cache.code_blocks.len(),
        streamed_len: finished_end,
    };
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

fn append_live_heading(lines: &mut Vec<RenderedLine>, actor: Option<&str>) {
    end_compact_rows(lines);
    lines.extend(
        actor
            .filter(|actor| !actor.is_empty())
            .map(assistant_actor_line),
    );
}

fn append_live_markdown(text: &str, wrap_width: usize, cache: &mut TranscriptCache) {
    if cache.settled.streamed_len > 0 {
        cache.lines.push(RenderedLine::empty());
    }
    let offset = cache.code_blocks.len();
    let mut md = render_markdown_wrapped(text, wrap_width);
    for rendered in &mut md.lines {
        if let Some(block_idx) = rendered.copy_block.as_mut() {
            *block_idx += offset;
        }
    }
    cache.code_blocks.extend(md.code_blocks);
    cache.lines.extend(md.lines);
}
