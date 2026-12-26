use std::borrow::Cow;
use std::collections::VecDeque;

use serde_json::Value;

use super::message_content::{MAX_MESSAGE_ID_BYTES, chunk_text, full_text, message_id};

const ANSWER_LIMIT_BYTES: usize = 64 * 1024;
const MAX_COLLECTED_MESSAGES: usize = 1024;
pub const OMISSION_MARKER: &str = "[earlier text omitted]";
const MAX_FAILURE_NOTICES: usize = 4;
const NOTICE_LIMIT_BYTES: usize = 240;

#[derive(Default)]
struct CollectedMessage {
    id: String,
    text: String,
}

pub struct AnswerCollector {
    longest_answer: usize,
    most_messages: usize,
    messages: VecDeque<CollectedMessage>,
    omitted: bool,
    message_without_id_ended: bool,
    notices: Vec<String>,
}

pub(crate) fn end_of_text(text: &str, limit: usize) -> Cow<'_, str> {
    if text.len() <= limit {
        return Cow::Borrowed(text);
    }
    let room = limit.saturating_sub(OMISSION_MARKER.len() + 1);
    let start = text.ceil_char_boundary(text.len() - room);
    Cow::Owned(format!("{OMISSION_MARKER}\n{}", &text[start..]))
}

fn replace_text(target: &mut String, text: &str) {
    target.clear();
    target.push_str(text);
}

impl Default for AnswerCollector {
    fn default() -> Self {
        Self::with_room_for(ANSWER_LIMIT_BYTES, MAX_COLLECTED_MESSAGES)
    }
}

impl AnswerCollector {
    pub fn with_room_for(longest_answer: usize, most_messages: usize) -> Self {
        Self {
            longest_answer,
            most_messages,
            messages: VecDeque::new(),
            omitted: false,
            message_without_id_ended: false,
            notices: Vec::new(),
        }
    }

    pub fn into_text(self) -> String {
        self.with_text(str::to_owned)
    }

    pub fn with_text<R>(&self, read: impl FnOnce(&str) -> R) -> R {
        let messages = self.messages.iter().map(|message| message.text.as_str());
        let texts: Vec<&str> = self
            .omitted
            .then_some(OMISSION_MARKER)
            .into_iter()
            .chain(messages.filter(|text| !text.is_empty()))
            .collect();
        let text = match texts.as_slice() {
            [only] => Cow::Borrowed(*only),
            _ => Cow::Owned(texts.join("\n")),
        };
        read(&end_of_text(&text, self.longest_answer))
    }

    pub fn push(&mut self, update: &Value) -> anyhow::Result<()> {
        let kind = update
            .get("sessionUpdate")
            .and_then(Value::as_str)
            .unwrap_or("");
        match kind {
            "agent_message_chunk" => {
                if let Some(text) = chunk_text(update).filter(|text| !text.is_empty()) {
                    let id = message_id(update);
                    if id.is_empty() {
                        self.start_new_line_after_ended_message();
                    }
                    self.change_message(id, &text, String::push_str)?;
                }
            }
            "agent_thought_chunk" | "agent_thought" | "tool_call" => {
                self.message_without_id_ended = true;
            }
            "agent_message" => {
                if let Some(content) = update.get("content") {
                    let text = full_text(content);
                    self.change_message(message_id(update), &text, replace_text)?;
                }
            }
            "notice" => self.push_notice(update),
            _ => {}
        }
        Ok(())
    }

    pub fn failure_context(&self) -> Option<String> {
        if self.notices.is_empty() {
            return None;
        }
        Some(self.notices.join("; "))
    }

    fn change_message(
        &mut self,
        id: &str,
        text: &str,
        change: fn(&mut String, &str),
    ) -> anyhow::Result<()> {
        anyhow::ensure!(
            id.len() <= MAX_MESSAGE_ID_BYTES,
            "agent message id exceeds the local size limit"
        );
        if let Some(message) = self.messages.iter_mut().rev().find(|known| known.id == id) {
            change(&mut message.text, text);
        } else if !text.is_empty() {
            self.messages.push_back(CollectedMessage {
                id: id.to_owned(),
                text: text.to_owned(),
            });
        }
        self.omit_oldest_text();
        Ok(())
    }

    fn start_new_line_after_ended_message(&mut self) {
        let ended = std::mem::take(&mut self.message_without_id_ended);
        let without_id = self
            .messages
            .iter_mut()
            .rev()
            .find(|known| known.id.is_empty());
        if ended
            && let Some(message) = without_id
            && !message.text.is_empty()
            && !message.text.ends_with('\n')
        {
            message.text.push('\n');
        }
    }

    fn omit_oldest_text(&mut self) {
        let (longest_answer, most_messages) = (self.longest_answer, self.most_messages);
        let mut count = self.messages.len();
        let mut bytes: usize = self.messages.iter().map(|message| message.text.len()).sum();
        while let Some(oldest) = self.messages.pop_front_if(|oldest| {
            count > most_messages || bytes - oldest.text.len() >= longest_answer
        }) {
            count -= 1;
            bytes -= oldest.text.len();
            self.omitted |= !oldest.text.is_empty();
        }
        if let Some(oldest) = self.messages.front_mut()
            && oldest.text.len() > 2 * longest_answer
        {
            let start = oldest
                .text
                .ceil_char_boundary(oldest.text.len() - longest_answer);
            oldest.text.drain(..start);
            self.omitted = true;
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
