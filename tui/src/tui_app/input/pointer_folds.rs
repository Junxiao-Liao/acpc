use crate::tui_app::state::{TranscriptItem, TuiState};

pub(super) fn toggle_thought_fold(state: &mut TuiState, key: usize) {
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
    let preceding = transcript
        .iter()
        .take(key)
        .rev()
        .take_while(same_actor)
        .count();
    let from_key = transcript.iter().skip(key).take_while(same_actor).count();
    let folds = key - preceding..key + from_key;
    let expanded = &mut state.streaming.expanded_transcript_folds;
    if folds.clone().any(|index| expanded.contains(&index)) {
        for index in folds {
            expanded.remove(&index);
        }
    } else {
        expanded.extend(folds);
    }
}
