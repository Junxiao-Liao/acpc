use std::collections::BTreeMap;
use std::io;

use rust_i18n::t;
use serde_json::Value;

use crate::cli::terminal_output::{write_answer_text, write_stderr_line};
use crate::notice_text::notice_of_update;
use crate::strings::cli;

const MAX_MESSAGES: usize = 64;
const MAX_MESSAGE_ID_BYTES: usize = 256;
const MAX_MESSAGE_BYTES: usize = 64 * 1024;

#[derive(Default)]
pub(crate) struct TerminalText {
    messages: BTreeMap<String, String>,
    last_message: Option<String>,
    line_is_open: bool,
}

impl TerminalText {
    pub(crate) fn show(&mut self, update: &Value) -> io::Result<()> {
        if let Some(message) = notice_of_update(update) {
            write_stderr_line(t!(cli::WARNING_LINE, message = visible_text(&message)));
        }
        write_answer_text(&self.push(update))
    }

    fn push(&mut self, update: &Value) -> String {
        let kind = update
            .get("sessionUpdate")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if matches!(kind, "tool_call" | "tool_call_update" | "state_update") {
            self.last_message.take_if(|id| id.is_empty());
        }
        let text = self.new_text(kind, update);
        if text.is_empty() {
            return text;
        }
        let id = message_id(update).unwrap_or_default();
        let continues = self.last_message.as_deref() == Some(id);
        let line_break = if self.line_is_open && !continues {
            "\n"
        } else {
            ""
        };
        self.last_message = Some(id.to_owned());
        self.line_is_open = !text.ends_with('\n');
        format!("{line_break}{text}")
    }

    fn new_text(&mut self, kind: &str, update: &Value) -> String {
        let Some(content) = update.get("content") else {
            return String::new();
        };
        let Some(id) = message_id(update) else {
            return match kind {
                "agent_message_chunk" | "agent_message" => visible_text(&content_text(content)),
                _ => String::new(),
            };
        };
        match kind {
            "agent_message_chunk" => {
                let text = content_text(content);
                if text.is_empty() {
                    return String::new();
                }
                if self.messages.len() < MAX_MESSAGES || self.messages.contains_key(id) {
                    let message = self.messages.entry(id.to_owned()).or_default();
                    append_bounded(message, &text);
                }
                visible_text(&text)
            }
            "agent_message" => {
                if content.is_null() {
                    let had_message = self.messages.remove(id).is_some();
                    return if had_message {
                        t!(cli::PLAIN_MESSAGE_CLEARED).into_owned()
                    } else {
                        String::new()
                    };
                }
                let replacement = content_text(content);
                let prior = self.messages.get(id).cloned().unwrap_or_default();
                if self.messages.len() < MAX_MESSAGES || self.messages.contains_key(id) {
                    self.messages.insert(id.to_owned(), replacement.clone());
                }
                if replacement == prior {
                    String::new()
                } else if prior.is_empty() {
                    visible_text(&replacement)
                } else if let Some(suffix) = replacement.strip_prefix(&prior) {
                    visible_text(suffix)
                } else {
                    visible_text(&t!(cli::PLAIN_MESSAGE_REPLACED, text = replacement))
                }
            }
            _ => String::new(),
        }
    }
}

fn message_id(update: &Value) -> Option<&str> {
    update
        .get("messageId")
        .and_then(Value::as_str)
        .filter(|id| id.len() <= MAX_MESSAGE_ID_BYTES)
}

fn append_bounded(message: &mut String, text: &str) {
    let remaining = MAX_MESSAGE_BYTES.saturating_sub(message.len());
    if remaining == 0 {
        return;
    }
    let mut end = remaining.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    message.push_str(&text[..end]);
}

fn content_text(content: &Value) -> String {
    if let Some(parts) = content.as_array() {
        return parts.iter().filter_map(text).collect::<Vec<_>>().join("");
    }
    text(content).unwrap_or_default().to_owned()
}

fn text(block: &Value) -> Option<&str> {
    if block.get("type").and_then(Value::as_str) != Some("text") {
        return None;
    }
    block.get("text").and_then(Value::as_str)
}

pub(crate) fn visible_text(text: &str) -> String {
    text.chars().filter(|c| visible(*c)).collect()
}

fn visible(character: char) -> bool {
    !character.is_control() || character == '\t' || character == '\n'
}
