use crate::tui_app::state::TuiState;

pub(super) fn toggle_thought_fold(state: &mut TuiState, key: usize) {
    let Some(crate::tui_app::state::TranscriptItem::Thought { actor, .. }) =
        state.streaming.transcript.get(key)
    else {
        return;
    };
    let actor = actor.clone();
    let same_actor = |item: &crate::tui_app::state::TranscriptItem| {
        matches!(
            item,
            crate::tui_app::state::TranscriptItem::Thought { actor: item_actor, .. }
                if item_actor == &actor
        )
    };
    let mut start = key;
    while start > 0 && same_actor(&state.streaming.transcript[start - 1]) {
        start -= 1;
    }
    let mut end = key + 1;
    while end < state.streaming.transcript.len() && same_actor(&state.streaming.transcript[end]) {
        end += 1;
    }
    if (start..end).any(|index| state.streaming.expanded_transcript_folds.contains(&index)) {
        for index in start..end {
            state.streaming.expanded_transcript_folds.remove(&index);
        }
    } else {
        for index in start..end {
            state.streaming.expanded_transcript_folds.insert(index);
        }
    }
}
