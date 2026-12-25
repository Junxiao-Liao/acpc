use std::collections::VecDeque;

use serde_json::Value;

use super::message_content::{MAX_MESSAGE_ID_BYTES, chunk_text, full_text, message_id};

const ANSWER_LIMIT_BYTES: usize = 64 * 1024;
const MAX_COLLECTED_MESSAGES: usize = 1024;
const OMISSION_MARKER: &str = "[earlier messages omitted]\n";
const TRUNCATION_MARKER: &str = "\n[answer truncated]";
const MAX_FAILURE_NOTICES: usize = 4;
const NOTICE_LIMIT_BYTES: usize = 240;

#[derive(Default)]
struct CollectedMessage {
    id: String,
    text: String,
    truncated: bool,
}

impl CollectedMessage {
    fn append(&mut self, part: &str) {
        if self.truncated {
            return;
        }
        let room = ANSWER_LIMIT_BYTES.saturating_sub(self.text.len());
        let kept = part.floor_char_boundary(room);
        self.text.push_str(&part[..kept]);
        self.truncated = kept < part.len();
    }

    fn replace(&mut self, text: &str) {
        self.text.clear();
        self.truncated = false;
        self.append(text);
    }
}

#[derive(Default)]
pub struct AnswerCollector {
    messages: VecDeque<CollectedMessage>,
    omitted: bool,
    notices: Vec<String>,
}

impl AnswerCollector {
    pub fn into_text(self) -> String {
        self.newest_text(ANSWER_LIMIT_BYTES)
    }

    pub fn with_text<R>(&self, read: impl FnOnce(&str) -> R) -> R {
        let mut visible = self.visible_messages();
        if !self.omitted
            && let Some(message) = visible.next()
            && !message.truncated
            && visible.next().is_none()
        {
            return read(&message.text);
        }
        read(&self.newest_text(ANSWER_LIMIT_BYTES))
    }

    pub fn push(&mut self, update: &Value) -> anyhow::Result<()> {
        let kind = update
            .get("sessionUpdate")
            .and_then(Value::as_str)
            .unwrap_or("");
        match kind {
            "agent_message_chunk" => {
                if let Some(text) = chunk_text(update) {
                    self.change_message(message_id(update), &text, CollectedMessage::append)?;
                }
            }
            "agent_message" => {
                if let Some(content) = update.get("content") {
                    let text = full_text(content);
                    self.change_message(message_id(update), &text, CollectedMessage::replace)?;
                }
            }
            "notice" => self.push_notice(update),
            _ => {}
        }
        Ok(())
    }

    pub(crate) fn newest_text(&self, limit: usize) -> String {
        let limit = limit.saturating_sub(OMISSION_MARKER.len() + TRUNCATION_MARKER.len());
        let visible: Vec<&CollectedMessage> = self.visible_messages().collect();
        let Some((newest, earlier)) = visible.split_last() else {
            return String::new();
        };
        let shown = newest.text.floor_char_boundary(limit);
        let fitting = earlier
            .iter()
            .rev()
            .scan(limit - shown, |room, message| {
                *room = room.checked_sub(message.text.len() + 1)?;
                Some(())
            })
            .count();
        let text = earlier
            .iter()
            .skip(earlier.len() - fitting)
            .map(|message| message.text.as_str())
            .chain([&newest.text[..shown]])
            .collect::<Vec<_>>()
            .join("\n");
        let omission = if self.omitted || fitting < earlier.len() {
            OMISSION_MARKER
        } else {
            ""
        };
        let truncation = if newest.truncated || shown < newest.text.len() {
            TRUNCATION_MARKER
        } else {
            ""
        };
        format!("{omission}{text}{truncation}")
    }

    pub fn failure_context(&self) -> Option<String> {
        if self.notices.is_empty() {
            return None;
        }
        Some(self.notices.join("; "))
    }

    fn visible_messages(&self) -> impl DoubleEndedIterator<Item = &CollectedMessage> {
        self.messages
            .iter()
            .filter(|message| !message.text.is_empty())
    }

    fn change_message(
        &mut self,
        id: &str,
        text: &str,
        change: fn(&mut CollectedMessage, &str),
    ) -> anyhow::Result<()> {
        anyhow::ensure!(
            id.len() <= MAX_MESSAGE_ID_BYTES,
            "agent message id exceeds the local size limit"
        );
        if let Some(message) = self.messages.iter_mut().rev().find(|known| known.id == id) {
            change(message, text);
        } else if !text.is_empty() {
            let mut message = CollectedMessage {
                id: id.to_owned(),
                ..CollectedMessage::default()
            };
            change(&mut message, text);
            self.messages.push_back(message);
        }
        self.omit_oldest_messages();
        Ok(())
    }

    fn omit_oldest_messages(&mut self) {
        let mut bytes: usize = self.messages.iter().map(|message| message.text.len()).sum();
        while self.messages.len() > 1
            && (bytes > ANSWER_LIMIT_BYTES || self.messages.len() > MAX_COLLECTED_MESSAGES)
        {
            let Some(oldest) = self.messages.pop_front() else {
                return;
            };
            bytes -= oldest.text.len();
            self.omitted |= !oldest.text.is_empty();
        }
    }

    fn push_notice(&mut self, update: &Value) {
        if self.notices.len() >= MAX_FAILURE_NOTICES {
            return;
        }
        let severity = update.get("severity").and_then(Value::as_str).unwrap_or("");
        if severity == "info" {
            return;
        }
        let title = update
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if title.is_empty() {
            return;
        }
        let description = update
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let mut line = if description.is_empty() {
            title.to_owned()
        } else {
            format!("{title} — {description}")
        };
        line.truncate(line.floor_char_boundary(NOTICE_LIMIT_BYTES));
        if !self.notices.iter().any(|existing| existing == &line) {
            self.notices.push(line);
        }
    }
}
