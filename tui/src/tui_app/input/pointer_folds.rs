use std::ops::Range;

use crate::tui_app::state::{FocusedTranscriptItem, TranscriptItem, TuiState};

pub(crate) fn toggle_transcript_item(state: &mut TuiState, item: &FocusedTranscriptItem) {
    match item {
        FocusedTranscriptItem::Fold(row) => toggle_fold(state, *row),
        FocusedTranscriptItem::StreamingThought => {
            let expanded = &mut state.streaming.streaming_thought_expanded;
            *expanded = !*expanded;
        }
        FocusedTranscriptItem::ToolCard(call_id) => {
            if !state.streaming.expanded_tool_cards.remove(call_id) {
                state.streaming.expanded_tool_cards.insert(call_id.clone());
            }
        }
        FocusedTranscriptItem::Worker(_)
        | FocusedTranscriptItem::Board(_)
        | FocusedTranscriptItem::Research(_) => {}
    }
    state.bump_transcript();
}

fn toggle_fold(state: &mut TuiState, row: usize) {
    let folds = match state.streaming.transcript.get(row) {
        Some(TranscriptItem::Thought { actor, .. }) => thoughts_around(state, row, actor.as_ref()),
        Some(TranscriptItem::WorkerMessage(_)) => row..row + 1,
        _ => return,
    };
    let expanded = &mut state.streaming.expanded_transcript_folds;
    if folds.clone().any(|index| expanded.contains(&index)) {
        for index in folds {
            expanded.remove(&index);
        }
    } else {
        expanded.extend(folds);
    }
}

fn thoughts_around(state: &TuiState, row: usize, actor: Option<&String>) -> Range<usize> {
    let same_actor = |item: &&TranscriptItem| {
        matches!(
            item,
            TranscriptItem::Thought { actor: item_actor, .. } if item_actor.as_ref() == actor
        )
    };
    let transcript = &state.streaming.transcript;
    let from_row = transcript.iter().skip(row).take_while(same_actor).count();
    state.first_of_thoughts(row)..row + from_row
}
