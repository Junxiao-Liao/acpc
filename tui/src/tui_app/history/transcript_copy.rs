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

pub(crate) fn answer_text<'a>(state: &'a TuiState, item: &'a TranscriptItem) -> Option<&'a str> {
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
