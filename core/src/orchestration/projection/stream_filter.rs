use serde_json::{Value, json};

use crate::orchestration::message_content::{MAX_MESSAGE_ID_BYTES, content_text, message_id};
use crate::orchestration::redaction::redact_update;

const DELEGATE_FENCE: &str = "```acpc-delegate";
const CLOSE_FENCE: &str = "```";

const MAX_FILTERED_MESSAGES: usize = 64;
const LONGEST_SHOWN_SECRET_START: usize = 4;

pub(crate) struct FallbackStreamFilter {
    messages: Vec<(String, MessageFilter)>,
    secrets: Vec<String>,
    filter_fallback: bool,
}

impl FallbackStreamFilter {
    pub(crate) fn new(secrets: Vec<String>, filter_fallback: bool) -> Self {
        Self {
            messages: Vec::new(),
            secrets: secrets
                .into_iter()
                .filter(|secret| !secret.is_empty())
                .collect(),
            filter_fallback,
        }
    }

    pub(crate) fn filter_update(&mut self, update: &Value) -> Vec<Value> {
        let kind = update.get("sessionUpdate").and_then(Value::as_str);
        let is_message = matches!(kind, Some("agent_message_chunk" | "agent_message"));
        let id = message_id(update);
        let continues = is_message && self.messages.last().is_some_and(|(last, _)| last == id);
        let held = (!continues).then(|| self.show_held_end()).flatten();
        let filtered = if is_message {
            self.filter_message(id, update)
        } else {
            Some(redact_update(update, &self.secrets))
        };
        held.into_iter().chain(filtered).collect()
    }

    fn filter_message(&mut self, id: &str, update: &Value) -> Option<Value> {
        if id.len() > MAX_MESSAGE_ID_BYTES {
            return None;
        }
        if update.get("sessionUpdate").and_then(Value::as_str) == Some("agent_message") {
            self.forget_message(id);
        }
        let content = update.get("content")?;
        if content.is_null() {
            self.forget_message(id);
            return Some(update.clone());
        }
        let text = if let Some(parts) = content.as_array() {
            let text = parts.iter().filter_map(content_text).collect::<Vec<_>>();
            if text.is_empty() {
                return Some(redact_update(update, &self.secrets));
            }
            text.join("")
        } else {
            match content_text(content) {
                Some(text) => text.to_owned(),
                None => return Some(redact_update(update, &self.secrets)),
            }
        };
        let filtered = self.filter_text(id, &text);
        if filtered.is_empty() {
            return None;
        }
        let mut update = update.clone();
        if let Some(map) = update.as_object_mut() {
            let value = if content.is_array() {
                json!([{"type":"text","text":filtered}])
            } else {
                json!({"type":"text","text":filtered})
            };
            map.insert("content".to_owned(), value);
        }
        Some(update)
    }

    pub(crate) fn flush(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.messages)
            .into_iter()
            .filter_map(|(id, mut message)| message_part(&id, &message.flush()))
            .collect()
    }

    fn show_held_end(&mut self) -> Option<Value> {
        let (id, message) = self.messages.last_mut()?;
        message_part(id, &message.show_held_end())
    }

    fn forget_message(&mut self, id: &str) {
        self.messages.retain(|(known, _)| known != id);
    }

    fn filter_text(&mut self, id: &str, text: &str) -> String {
        if let Some((_, message)) = self.messages.iter_mut().rfind(|(known, _)| known == id) {
            return message.push(text);
        }
        if self.messages.len() >= MAX_FILTERED_MESSAGES {
            self.messages.retain(|(_, message)| message.holds_text());
        }
        if self.messages.len() >= MAX_FILTERED_MESSAGES {
            self.messages.remove(0);
        }
        let mut message = MessageFilter::new(self.secrets.clone(), self.filter_fallback);
        let filtered = message.push(text);
        self.messages.push((id.to_owned(), message));
        filtered
    }
}

fn message_part(id: &str, text: &str) -> Option<Value> {
    if text.is_empty() {
        return None;
    }
    let message_id = (!id.is_empty()).then(|| ("messageId".to_owned(), json!(id)));
    let update: serde_json::Map<_, _> = [
        ("sessionUpdate".to_owned(), json!("agent_message_chunk")),
        ("content".to_owned(), json!({"type": "text", "text": text})),
    ]
    .into_iter()
    .chain(message_id)
    .collect();
    Some(update.into())
}

struct MessageFilter {
    redaction_pending: String,
    shown: usize,
    pending: String,
    in_block: bool,
    secrets: Vec<String>,
    filter_fallback: bool,
}

impl MessageFilter {
    fn new(secrets: Vec<String>, filter_fallback: bool) -> Self {
        Self {
            redaction_pending: String::new(),
            shown: 0,
            pending: String::new(),
            in_block: false,
            secrets,
            filter_fallback,
        }
    }

    fn holds_text(&self) -> bool {
        self.in_block || !self.pending.is_empty() || self.redaction_pending.len() > self.shown
    }

    fn push(&mut self, text: &str) -> String {
        self.redaction_pending.push_str(text);
        for secret in &self.secrets {
            while let Some(start) = self.redaction_pending.find(secret) {
                self.redaction_pending
                    .replace_range(start..start + secret.len(), "[redacted delegation secret]");
                self.shown = self.shown.min(start);
            }
        }
        let keep = self
            .secrets
            .iter()
            .map(|secret| suffix_prefix_len(&self.redaction_pending, secret))
            .max()
            .unwrap_or(0);
        let safe = self.redaction_pending.len() - keep;
        let released = self.redaction_pending.drain(..safe).collect::<String>();
        self.pending.push_str(&released[self.shown.min(safe)..]);
        self.shown = self.shown.saturating_sub(safe);
        if !self.filter_fallback {
            return std::mem::take(&mut self.pending);
        }
        self.scan_pending(false)
    }

    fn scan_pending(&mut self, finalize: bool) -> String {
        let mut output = String::new();
        loop {
            if self.in_block {
                if self.pending.len() > 128 * 1024 {
                    self.pending.clear();
                    continue;
                }
                if let Some(end) = self.pending.find(CLOSE_FENCE) {
                    self.pending.drain(..end + CLOSE_FENCE.len());
                    self.in_block = false;
                    continue;
                }
                if finalize {
                    self.pending.clear();
                    break;
                }
                let keep = suffix_prefix_len(&self.pending, CLOSE_FENCE);
                let safe = self.pending.len() - keep;
                self.pending.drain(..safe);
                break;
            }
            if let Some(start) = self.pending.find(DELEGATE_FENCE) {
                output.push_str(&self.pending[..start]);
                self.pending.drain(..start + DELEGATE_FENCE.len());
                self.in_block = true;
                continue;
            }
            let keep = if finalize {
                0
            } else {
                suffix_prefix_len(&self.pending, DELEGATE_FENCE)
            };
            let safe = self.pending.len() - keep;
            output.push_str(&self.pending[..safe]);
            self.pending.drain(..safe);
            break;
        }
        output
    }

    fn show_held_end(&mut self) -> String {
        if self.redaction_pending.len() > LONGEST_SHOWN_SECRET_START {
            return String::new();
        }
        self.pending.push_str(&self.redaction_pending[self.shown..]);
        self.shown = self.redaction_pending.len();
        if self.in_block {
            return String::new();
        }
        std::mem::take(&mut self.pending)
    }

    fn flush(&mut self) -> String {
        let released = std::mem::take(&mut self.redaction_pending);
        self.pending.push_str(&released[self.shown..]);
        self.shown = 0;
        if !self.filter_fallback {
            return std::mem::take(&mut self.pending);
        }
        self.scan_pending(true)
    }
}

fn suffix_prefix_len(text: &str, prefix: &str) -> usize {
    let max = prefix.len().saturating_sub(1).min(text.len());
    for length in (1..=max).rev() {
        if text.is_char_boundary(text.len() - length)
            && prefix.is_char_boundary(length)
            && text.ends_with(&prefix[..length])
        {
            return length;
        }
    }
    0
}
