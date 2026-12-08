use anyhow::ensure;
use serde_json::Value;

use crate::orchestration::projection::{ProjectionSender, publish_usage};
use crate::orchestration::usage_update::UsagePatch;
use crate::session::Session;

const ANSWER_LIMIT_BYTES: usize = 64 * 1024;

pub(super) async fn collect_answer(
    session: &mut Session,
    prompt: &str,
    scope: &str,
    sender: &ProjectionSender,
) -> anyhow::Result<String> {
    let mut collector = AnswerCollector::default();
    let version = session.negotiated.version;
    session
        .prompt(prompt, async |update| -> anyhow::Result<()> {
            if let Some(patch) = UsagePatch::parse(&update, version) {
                publish_usage(sender, scope, patch).await?;
            }
            collector.push(&update)
        })
        .await?;
    Ok(collector.into_text())
}

#[derive(Default)]
pub struct AnswerCollector {
    message_id: Option<String>,
    text: String,
}

impl AnswerCollector {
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
