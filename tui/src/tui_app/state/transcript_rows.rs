use crate::tui_app::state::{FocusedTranscriptItem, TranscriptItem, TuiState};
use crate::tui_app::worker_display::active_actor_label;

impl TuiState {
    pub(crate) fn push_row(&mut self, row: TranscriptItem) -> usize {
        self.streaming.transcript.push(row);
        self.bump_transcript();
        self.streaming.transcript.len() - 1
    }

    pub(crate) fn push_system(&mut self, text: impl Into<String>) {
        self.push_row(TranscriptItem::System(text.into()));
    }

    pub(crate) fn push_error(&mut self, text: impl Into<String>) {
        self.push_row(TranscriptItem::Error(text.into()));
    }

    pub(crate) fn last_row_says(&self, text: &str) -> bool {
        matches!(
            self.streaming.transcript.last(),
            Some(TranscriptItem::System(shown) | TranscriptItem::Error(shown)) if shown == text
        )
    }

    pub(crate) fn push_message(
        &mut self,
        message_key: String,
        text: String,
        actor: Option<String>,
    ) {
        let index = self.push_row(TranscriptItem::Assistant { text, actor });
        if !message_key.is_empty() {
            self.streaming.message_positions.insert(message_key, index);
        }
    }

    fn push_thought(&mut self, text: String, actor: Option<String>) {
        let index = self.push_row(TranscriptItem::Thought { text, actor });
        if std::mem::take(&mut self.streaming.streaming_thought_expanded) {
            self.streaming.expanded_transcript_folds.insert(index);
        }
    }

    pub(crate) fn pushed_message_mut(&mut self, message_key: &str) -> Option<&mut String> {
        let index = *self.streaming.message_positions.get(message_key)?;
        match self.streaming.transcript.get_mut(index)? {
            TranscriptItem::Assistant { text, .. } => Some(text),
            _ => None,
        }
    }

    pub(crate) fn remove_pushed_message(&mut self, message_key: &str) {
        if let Some(index) = self.streaming.message_positions.remove(message_key) {
            self.remove_transcript_item(index);
        }
    }

    pub(crate) fn remove_transcript_item(&mut self, index: usize) -> Option<TranscriptItem> {
        if index >= self.streaming.transcript.len() {
            return None;
        }
        let removed = self.streaming.transcript.remove(index);
        let row_after_removal = |row: usize| if row > index { row - 1 } else { row };
        self.streaming
            .message_positions
            .retain(|_, row| *row != index);
        for row in self.streaming.message_positions.values_mut() {
            *row = row_after_removal(*row);
        }
        self.move_opened_rows(|row| (row != index).then(|| row_after_removal(row)));
        self.streaming.binding_start_index = row_after_removal(self.streaming.binding_start_index);
        self.bump_transcript();
        Some(removed)
    }

    pub(crate) fn move_opened_rows(&mut self, new_place: impl Fn(usize) -> Option<usize>) {
        self.streaming.expanded_transcript_folds =
            std::mem::take(&mut self.streaming.expanded_transcript_folds)
                .into_iter()
                .filter_map(&new_place)
                .collect();
        self.streaming.focused_transcript_item = self
            .streaming
            .focused_transcript_item
            .take()
            .and_then(|focused| match focused {
                FocusedTranscriptItem::Thought(row) => {
                    new_place(row).map(FocusedTranscriptItem::Thought)
                }
                other => Some(other),
            });
    }

    pub(crate) fn commit_streaming_thought(&mut self) {
        if self.streaming.streaming_thought.is_empty() {
            return;
        }
        let text = std::mem::take(&mut self.streaming.streaming_thought);
        let actor = self.answering_actor();
        self.push_thought(text, actor);
        if self.streaming.focused_transcript_item == Some(FocusedTranscriptItem::StreamingThought) {
            let last = self.streaming.transcript.len().saturating_sub(1);
            self.streaming.focused_transcript_item =
                Some(FocusedTranscriptItem::Thought(self.first_of_thoughts(last)));
        }
    }

    pub(crate) fn first_of_thoughts(&self, row: usize) -> usize {
        let transcript = &self.streaming.transcript;
        let Some(TranscriptItem::Thought { actor, .. }) = transcript.get(row) else {
            return row;
        };
        let same_actor = |item: &&TranscriptItem| matches!(item, TranscriptItem::Thought { actor: other, .. } if other == actor);
        row - transcript
            .iter()
            .take(row)
            .rev()
            .take_while(same_actor)
            .count()
    }

    pub(crate) fn flush_streaming(&mut self) {
        self.commit_streaming_thought();
        self.set_answer_aside();
        self.streaming.streaming_actor = None;
        self.streaming.streaming_message_id = None;
    }

    pub(crate) fn set_answer_aside(&mut self) {
        if self.streaming.streaming_assistant.is_empty() {
            return;
        }
        let text = std::mem::take(&mut self.streaming.streaming_assistant);
        let actor = self.answering_actor();
        let message_id = self.streaming.streaming_message_id.take();
        self.push_message(message_id.unwrap_or_default(), text, actor);
    }

    fn answering_actor(&self) -> Option<String> {
        self.streaming
            .streaming_actor
            .clone()
            .or_else(|| active_actor_label(self))
    }
}
