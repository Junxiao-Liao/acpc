use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::render_transcript::plan_text;
use crate::tui_app::state::{TranscriptItem, TuiState};

pub(crate) fn last_assistant_message(state: &TuiState) -> Option<String> {
    for item in state.streaming.transcript.iter().rev() {
        if let Some(text) = answer_text(state, item) {
            let trimmed = text.trim_end();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    if !state.streaming.streaming_assistant.trim().is_empty() {
        return Some(state.streaming.streaming_assistant.trim_end().to_owned());
    }
    None
}

fn answer_text<'a>(state: &'a TuiState, item: &'a TranscriptItem) -> Option<&'a str> {
    match item {
        TranscriptItem::Assistant { text, .. } => Some(text),
        TranscriptItem::Research(turn_id) => {
            let run = state.streaming.research_runs.get(turn_id)?;
            run.report.as_ref().map(|report| report.text.as_str())
        }
        _ => None,
    }
}

pub(crate) fn last_code_block(state: &TuiState) -> Option<String> {
    for item in state.streaming.transcript.iter().rev() {
        if let Some(text) = answer_text(state, item)
            && let Some(block) = extract_last_fence(text)
        {
            return Some(block);
        }
    }
    None
}

fn extract_last_fence(text: &str) -> Option<String> {
    let mut last: Option<String> = None;
    let mut in_block = false;
    let mut current = String::new();
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            if in_block {
                in_block = false;
                last = Some(std::mem::take(&mut current));
            } else {
                in_block = true;
                current.clear();
            }
            continue;
        }
        if in_block {
            if !current.is_empty() {
                current.push('\n');
            }
            current.push_str(line);
        }
    }
    last.filter(|block| !block.trim().is_empty())
}

pub(crate) fn transcript_text(state: &TuiState, count: Option<usize>, turn_only: bool) -> String {
    let items = if turn_only {
        last_turn_items(state)
    } else {
        let start = match count {
            Some(n) => state.streaming.transcript.len().saturating_sub(n),
            None => state
                .streaming
                .binding_start_index
                .min(state.streaming.transcript.len()),
        };
        state.streaming.transcript.get(start..).unwrap_or_default()
    };
    let mut out = String::new();
    for item in items {
        match (item, answer_text(state, item)) {
            (TranscriptItem::Research(_), Some(report)) => push_block(&mut out, report),
            _ => render_item_text(item, &mut out, turn_only || state.streaming.full_detail),
        }
    }
    if turn_only && !state.streaming.streaming_assistant.is_empty() {
        push_block(&mut out, &state.streaming.streaming_assistant);
    }
    out.trim_end().to_owned()
}

fn last_turn_items(state: &TuiState) -> &[TranscriptItem] {
    let mut start = state.streaming.transcript.len();
    for (idx, item) in state.streaming.transcript.iter().enumerate().rev() {
        if matches!(item, TranscriptItem::User(_)) {
            start = idx;
            break;
        }
    }
    if start == state.streaming.transcript.len() && !state.streaming.transcript.is_empty() {
        start = state
            .streaming
            .binding_start_index
            .min(state.streaming.transcript.len());
    }
    state.streaming.transcript.get(start..).unwrap_or_default()
}

fn push_block(out: &mut String, text: &str) {
    if !out.is_empty() {
        out.push('\n');
    }
    out.push_str(text.trim_end());
    out.push('\n');
}

fn render_item_text(item: &TranscriptItem, out: &mut String, include_detail: bool) {
    match item {
        TranscriptItem::User(text) => {
            if !out.is_empty() {
                out.push('\n');
            }
            for line in text.trim_end().lines() {
                out.push_str("> ");
                out.push_str(line);
                out.push('\n');
            }
            out.push('\n');
        }
        TranscriptItem::Assistant { text, .. } => {
            push_block(out, text);
        }
        TranscriptItem::Thought { text, actor } => {
            if !include_detail {
                return;
            }
            let label = match actor.as_deref().filter(|a| !a.is_empty()) {
                Some(actor) => t!(app::COPY_THINKING_ACTOR, actor = actor).into_owned(),
                None => t!(app::COPY_THINKING).into_owned(),
            };
            push_block(out, &format!("{label}\n{}", text.trim_end()));
        }
        TranscriptItem::Tool {
            title,
            status,
            input,
            output,
            exit_code,
            ..
        } => {
            let clean = title.lines().next().unwrap_or("").trim();
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&format!("- {clean} [{status}]"));
            out.push('\n');
            if include_detail {
                if let Some(input) = input.as_deref().filter(|value| !value.trim().is_empty()) {
                    for line in input.trim_end().lines() {
                        out.push_str("  ");
                        out.push_str(line);
                        out.push('\n');
                    }
                }
                if !output.trim().is_empty() {
                    for line in output.trim_end().lines() {
                        out.push_str("  ");
                        out.push_str(line);
                        out.push('\n');
                    }
                }
                if let Some(code) = exit_code {
                    out.push_str(&format!("  {}\n", t!(app::EXIT_CODE, code = code)));
                }
            }
            out.push('\n');
        }
        TranscriptItem::WorkerAnchor(_) | TranscriptItem::Research(_) => {}
        TranscriptItem::Plan(steps) => push_block(out, &plan_text(steps)),
        TranscriptItem::System(text) | TranscriptItem::Error(text) => {
            push_block(out, &format!("· {}", text.trim_end()));
        }
    }
}
