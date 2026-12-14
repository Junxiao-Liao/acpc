use anyhow::ensure;
use serde_json::Value;

use crate::orchestration::projection::{ProjectionSender, publish_usage};
use crate::orchestration::usage_update::UsagePatch;
use crate::session::Session;
use crate::turn_queue::TurnOutcome;

const ANSWER_LIMIT_BYTES: usize = 64 * 1024;

pub(super) async fn collect_answer(
    session: &mut Session,
    prompt: &str,
    scope: &str,
    sender: &ProjectionSender,
) -> anyhow::Result<String> {
    let collector = std::sync::Arc::new(std::sync::Mutex::new(AnswerCollector::default()));
    let version = session.negotiated.version;
    let scope_owned = scope.to_owned();
    let sender_owned = sender.clone();
    let collector_ref = std::sync::Arc::clone(&collector);
    ensure!(
        !sender.cancellation.is_cancelled(),
        "orchestration turn cancelled"
    );
    let scoped_broker = sender
        .broker
        .as_ref()
        .map(|broker| broker.scoped(session.scope));
    let outcome = session
        .prompt_controlled(
            prompt,
            scoped_broker.as_ref(),
            sender.cancellation.clone(),
            async move |update| -> anyhow::Result<()> {
                if let Some(patch) = UsagePatch::parse(&update, version) {
                    publish_usage(&sender_owned, &scope_owned, patch).await?;
                }
                collector_ref
                    .lock()
                    .map_err(|_| anyhow::anyhow!("answer collector poisoned"))?
                    .push(&update)
            },
        )
        .await?;
    ensure!(
        outcome == TurnOutcome::Finished,
        "orchestration turn cancelled"
    );
    let mut guard = collector
        .lock()
        .map_err(|_| anyhow::anyhow!("answer collector poisoned"))?;
    let answer = std::mem::take(&mut *guard).into_text();
    ensure!(!answer.trim().is_empty(), "orchestration answer was empty");
    Ok(answer)
}

#[derive(Default)]
pub struct AnswerCollector {
    message_id: Option<String>,
    text: String,
}

impl AnswerCollector {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn into_text(self) -> String {
        self.text
    }

    pub fn push(&mut self, update: &Value) -> anyhow::Result<()> {
        let kind = update
            .get("sessionUpdate")
            .and_then(Value::as_str)
            .unwrap_or("");
        match kind {
            "agent_message_chunk" => {
                let message_id = message_id(update);
                if self.message_id.as_deref() != Some(message_id) {
                    self.message_id = Some(message_id.to_owned());
                    self.text.clear();
                }
                if let Some(text) = chunk_text(update) {
                    append_bounded(&mut self.text, text)?;
                }
            }
            "agent_message" => {
                let message_id = message_id(update);
                if self.message_id.as_deref() != Some(message_id) {
                    self.message_id = Some(message_id.to_owned());
                    self.text.clear();
                }
                match update.get("content") {
                    None => {}
                    Some(Value::Null) => self.text.clear(),
                    Some(Value::Array(_)) => self.text = full_text(update)?,
                    Some(_) => {}
                }
            }
            _ => {}
        }
        Ok(())
    }
}

fn append_bounded(text: &mut String, part: &str) -> anyhow::Result<()> {
    ensure!(
        text.len().saturating_add(part.len()) <= ANSWER_LIMIT_BYTES,
        "orchestration answer exceeds the local size limit"
    );
    text.push_str(part);
    Ok(())
}

fn message_id(update: &Value) -> &str {
    update
        .get("messageId")
        .and_then(Value::as_str)
        .unwrap_or("")
}

fn chunk_text(update: &Value) -> Option<&str> {
    let content = update.get("content")?;
    if content.get("type").and_then(Value::as_str) != Some("text") {
        return None;
    }
    content.get("text").and_then(Value::as_str)
}

fn full_text(update: &Value) -> anyhow::Result<String> {
    let mut text = String::new();
    let Some(content) = update.get("content").and_then(Value::as_array) else {
        return Ok(text);
    };
    for part in content
        .iter()
        .filter(|item| item.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|item| item.get("text").and_then(Value::as_str))
    {
        append_bounded(&mut text, part)?;
    }
    Ok(text)
}
