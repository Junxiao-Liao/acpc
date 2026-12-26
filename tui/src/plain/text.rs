use std::collections::BTreeMap;
use std::io;

use rust_i18n::t;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::cli::terminal_output::{write_answer_text, write_stderr_line};
use crate::notice_text::notice_of_update;
use crate::strings::cli;

#[derive(Default)]
pub(crate) struct TerminalText {
    messages: BTreeMap<String, PrintedText>,
    last_message: Option<String>,
    line_is_open: bool,
}

#[derive(Default)]
struct PrintedText {
    length: usize,
    digest: Sha256,
}

impl PrintedText {
    fn add(&mut self, text: &str) {
        self.length += text.len();
        self.digest.update(text);
    }

    fn rest_of<'a>(&self, whole: &'a str) -> Option<&'a str> {
        let (printed, rest) = whole.split_at_checked(self.length)?;
        (Sha256::digest(printed) == self.digest.clone().finalize()).then_some(rest)
    }
}

impl TerminalText {
    pub(crate) fn show(&mut self, update: &Value) -> io::Result<()> {
        if let Some(message) = notice_of_update(update) {
            write_stderr_line(t!(cli::WARNING_LINE, message = message));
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
                "agent_message_chunk" | "agent_message" => content_text(content),
                _ => String::new(),
            };
        };
        match kind {
            "agent_message_chunk" => {
                let text = content_text(content);
                if text.is_empty() {
                    return String::new();
                }
                self.messages.entry(id.to_owned()).or_default().add(&text);
                text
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
                let whole = content_text(content);
                let printed = self.messages.entry(id.to_owned()).or_default();
                if let Some(rest) = printed.rest_of(&whole) {
                    printed.add(rest);
                    return rest.to_owned();
                }
                *printed = PrintedText::default();
                printed.add(&whole);
                t!(cli::PLAIN_MESSAGE_REPLACED, text = whole).into_owned()
            }
            _ => String::new(),
        }
    }
}

fn message_id(update: &Value) -> Option<&str> {
    update.get("messageId").and_then(Value::as_str)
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
