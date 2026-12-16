use serde_json::Value;

use crate::orchestration::message_content::{
    MAX_MESSAGE_ID_BYTES, MAX_STREAM_MESSAGES, content_text, message_id,
};
use crate::orchestration::redaction::redact_update;

const DELEGATE_FENCE: &str = "```acpc-delegate";
const CLOSE_FENCE: &str = "```";

#[derive(Clone, Copy)]
pub(super) enum FlushStream {
    AgentMessage,
    AgentThought,
}

impl FlushStream {
    pub(super) fn update_kind(self) -> &'static str {
        match self {
            Self::AgentMessage => "agent_message_chunk",
            Self::AgentThought => "agent_thought_chunk",
        }
    }

    fn key(self, message_id: &str) -> String {
        let prefix = match self {
            Self::AgentMessage => "message",
            Self::AgentThought => "thought",
        };
        format!("{prefix}:{message_id}")
    }
}

pub(super) struct FallbackStreamFilter {
    messages: std::collections::BTreeMap<String, MessageFilter>,
    order: Vec<(FlushStream, String)>,
    secrets: Vec<String>,
    filter_fallback: bool,
}

impl FallbackStreamFilter {
    pub(super) fn new(secrets: Vec<String>, filter_fallback: bool) -> Self {
        Self {
            messages: std::collections::BTreeMap::new(),
            order: Vec::new(),
            secrets: secrets
                .into_iter()
                .filter(|secret| !secret.is_empty())
                .collect(),
            filter_fallback,
        }
    }

    pub(super) fn filter_update(&mut self, update: &Value) -> Option<Value> {
        let kind = update.get("sessionUpdate").and_then(Value::as_str)?;
        let stream = match kind {
            "agent_message_chunk" | "agent_message" => FlushStream::AgentMessage,
            "agent_thought_chunk" | "agent_thought" => FlushStream::AgentThought,
            _ => return Some(redact_update(update, &self.secrets)),
        };
        let id = message_id(update).to_owned();
        if id.len() > MAX_MESSAGE_ID_BYTES {
            return None;
        }
        if matches!(kind, "agent_message" | "agent_thought") {
            self.reset_message(stream, &id);
        }
        let content = update.get("content")?;
        if content.is_null() {
            self.reset_message(stream, &id);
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
        let key = stream.key(&id);
        if !self.messages.contains_key(&key) && self.order.len() >= MAX_STREAM_MESSAGES {
            return None;
        }
        let filtered = self.message_mut(stream, &id).push(&text);
        if filtered.is_empty() {
            return None;
        }
        let mut update = update.clone();
        if content.is_array() {
            update["content"] = serde_json::json!([{"type":"text","text":filtered}]);
        } else {
            update["content"] = serde_json::json!({"type":"text","text":filtered});
        }
        Some(update)
    }

    pub(super) fn flush(&mut self) -> Vec<(FlushStream, String, String)> {
        let mut flushed = Vec::new();
        for (stream, id) in std::mem::take(&mut self.order) {
            if let Some(mut message) = self.messages.remove(&stream.key(&id)) {
                let text = message.flush();
                if !text.is_empty() {
                    flushed.push((stream, id, text));
                }
            }
        }
        flushed
    }

    fn reset_message(&mut self, stream: FlushStream, id: &str) {
        let key = stream.key(id);
        self.messages.remove(&key);
        self.order
            .retain(|(ordered_stream, ordered_id)| ordered_stream.key(ordered_id) != key);
    }

    fn message_mut(&mut self, stream: FlushStream, id: &str) -> &mut MessageFilter {
        let key = stream.key(id);
        if !self.messages.contains_key(&key) {
            self.order
                .retain(|(ordered_stream, ordered_id)| ordered_stream.key(ordered_id) != key);
            self.order.push((stream, id.to_owned()));
            self.messages.insert(
                key.clone(),
                MessageFilter::new(self.secrets.clone(), self.filter_fallback),
            );
        }
        self.messages
            .get_mut(&key)
            .unwrap_or_else(|| unreachable!("message filter inserted"))
    }
}

struct MessageFilter {
    redaction_pending: String,
    pending: String,
    in_block: bool,
    secrets: Vec<String>,
    filter_fallback: bool,
}

impl MessageFilter {
    fn new(secrets: Vec<String>, filter_fallback: bool) -> Self {
        Self {
            redaction_pending: String::new(),
            pending: String::new(),
            in_block: false,
            secrets,
            filter_fallback,
        }
    }

    fn push(&mut self, text: &str) -> String {
        self.redaction_pending.push_str(text);
        for secret in &self.secrets {
            while let Some(start) = self.redaction_pending.find(secret) {
                self.redaction_pending
                    .replace_range(start..start + secret.len(), "[redacted delegation secret]");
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
        self.pending.push_str(&released);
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

    fn flush(&mut self) -> String {
        let released = std::mem::take(&mut self.redaction_pending);
        self.pending.push_str(&released);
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
