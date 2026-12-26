use crate::tui_app::state::{FocusedTranscriptItem, TranscriptItem, TuiState};

pub(crate) fn toggle_transcript_item(state: &mut TuiState, item: &FocusedTranscriptItem) {
    match item {
        FocusedTranscriptItem::Thought(row) => toggle_thought_fold(state, *row),
        FocusedTranscriptItem::StreamingThought => {
            let expanded = &mut state.streaming.streaming_thought_expanded;
            *expanded = !*expanded;
        }
        FocusedTranscriptItem::ToolCard(call_id) => {
            if !state.streaming.expanded_tool_cards.remove(call_id) {
                state.streaming.expanded_tool_cards.insert(call_id.clone());
            }
        }
        FocusedTranscriptItem::Worker(_) | FocusedTranscriptItem::Research(_) => {}
    }
    state.bump_transcript();
}

fn toggle_thought_fold(state: &mut TuiState, key: usize) {
    let transcript = &state.streaming.transcript;
    let Some(TranscriptItem::Thought { actor, .. }) = transcript.get(key) else {
        return;
    };
    let same_actor = |item: &&TranscriptItem| {
        matches!(
            item,
            TranscriptItem::Thought { actor: item_actor, .. } if item_actor == actor
        )
    };
    let from_key = transcript.iter().skip(key).take_while(same_actor).count();
    let folds = state.first_of_thoughts(key)..key + from_key;
    let expanded = &mut state.streaming.expanded_transcript_folds;
    if folds.clone().any(|index| expanded.contains(&index)) {
        for index in folds {
            expanded.remove(&index);
        }
    } else {
        expanded.extend(folds);
    }
}
