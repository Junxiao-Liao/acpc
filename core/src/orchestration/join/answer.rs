use anyhow::ensure;
use serde_json::Value;

use crate::approvals::review_routing::DecisionReviewRouter;
use crate::orchestration::message_content::{
    MAX_MESSAGE_ID_BYTES, MAX_STREAM_MESSAGES, chunk_text, full_text, message_id,
};
use crate::orchestration::policy::OrchestrationTier;
use crate::orchestration::projection::{
    ProjectionMeta, ProjectionSender, publish_active, publish_usage, scoped_with_meta,
};
use crate::orchestration::stream_filter::FallbackStreamFilter;
use crate::orchestration::usage_update::UsagePatch;
use crate::session::{PromptSteering, Session};

pub(crate) use crate::orchestration::redaction::{redact_text, redact_update};

use crate::turn_queue::TurnOutcome;

const ANSWER_LIMIT_BYTES: usize = 64 * 1024;
const TRUNCATION_MARKER: &str = "\n[answer truncated]";

pub(crate) struct AnswerCollection<'a> {
    pub session: &'a mut Session,
    pub prompt: &'a str,
    pub scope: &'a str,
    pub sender: &'a ProjectionSender,
    pub meta: &'a ProjectionMeta,
    pub secrets: Vec<String>,
    pub fallback_enabled: bool,
    pub require_non_empty: bool,
    pub review_router: Option<std::sync::Arc<dyn DecisionReviewRouter>>,
    pub steering: Option<&'a mut PromptSteering>,
}

pub(crate) async fn collect_answer(request: AnswerCollection<'_>) -> anyhow::Result<String> {
    let AnswerCollection {
        session,
        prompt,
        scope,
        sender,
        meta,
        secrets,
        fallback_enabled,
        require_non_empty,
        review_router,
        steering,
    } = request;
    let collector = std::sync::Arc::new(std::sync::Mutex::new(AnswerCollector::default()));
    let filter_fallback = fallback_enabled && meta.tier != OrchestrationTier::Worker;
    let stream_filtered = filter_fallback || secrets.iter().any(|secret| !secret.is_empty());
    let live_filter = std::sync::Arc::new(std::sync::Mutex::new(FallbackStreamFilter::new(
        secrets.clone(),
        filter_fallback,
    )));
    let version = session.negotiated.version;
    let scope_owned = scope.to_owned();
    let sender_owned = sender.clone();
    let collector_ref = std::sync::Arc::clone(&collector);
    let filter_ref = std::sync::Arc::clone(&live_filter);
    let collector_secrets = secrets.clone();
    let flush_meta = meta.clone();
    let meta = meta.clone();
    ensure!(
        !sender.cancellation.is_cancelled(),
        "orchestration turn cancelled"
    );
    let origin = meta.tier.label(meta.worker_name.as_deref());
    let scoped_broker = scoped_answer_broker(sender, session.scope, origin, review_router);
    let (steer_rx, steer_tx) = match steering {
        Some(pipe) => (Some(&mut pipe.requests), Some(pipe.outcomes.clone())),
        None => (None, None),
    };
    let outcome = session
        .prompt_controlled_with_steering(
            prompt,
            scoped_broker.as_ref(),
            sender.cancellation.clone(),
            async move |update| -> anyhow::Result<()> {
                let redacted = redact_update(&update, &collector_secrets);
                let usage = UsagePatch::parse(&redacted, version);
                if let Some(patch) = usage {
                    publish_usage(&sender_owned, &scope_owned, patch).await?;
                } else if !matches!(
                    redacted.get("sessionUpdate").and_then(Value::as_str),
                    Some("user_message" | "user_message_chunk")
                ) {
                    let filtered = if stream_filtered {
                        let mut filter = filter_ref
                            .lock()
                            .map_err(|_| anyhow::anyhow!("answer stream filter poisoned"))?;
                        filter.filter_update(&redacted)
                    } else {
                        Some(redacted.clone())
                    };
                    if let Some(filtered) = filtered {
                        publish_active(
                            &sender_owned,
                            scoped_with_meta(&scope_owned, &meta, filtered),
                        )
                        .await?;
                    }
                }
                let mut collector = collector_ref
                    .lock()
                    .map_err(|_| anyhow::anyhow!("answer collector poisoned"))?;
                collector.push(&redacted)
            },
            steer_rx,
            steer_tx,
        )
        .await?;
    ensure!(
        outcome == TurnOutcome::Finished,
        "orchestration turn cancelled"
    );
    finish_answer(AnswerFinish {
        sender,
        scope,
        flush_meta: &flush_meta,
        stream_filtered,
        live_filter,
        collector,
        secrets: &secrets,
        require_non_empty,
    })
    .await
}


const MAX_FAILURE_NOTICES: usize = 4;
const NOTICE_LIMIT_BYTES: usize = 240;

#[derive(Default)]
pub struct AnswerCollector {
    order: Vec<String>,
    messages: std::collections::BTreeMap<String, String>,
    truncated: bool,
    notices: Vec<String>,
}

impl AnswerCollector {
    pub fn text(&self) -> String {
        self.joined_text()
    }

    pub fn into_text(self) -> String {
        self.joined_text()
    }

    pub fn with_text<R>(&self, read: impl FnOnce(&str) -> R) -> R {
        let mut visible = self
            .order
            .iter()
            .filter_map(|id| self.messages.get(id))
            .filter(|message| !message.is_empty());
        if !self.truncated
            && let Some(message) = visible.next()
            && visible.next().is_none()
        {
            return read(message);
        }
        read(&self.joined_text())
    }

    pub fn push(&mut self, update: &Value) -> anyhow::Result<()> {
        let kind = update
            .get("sessionUpdate")
            .and_then(Value::as_str)
            .unwrap_or("");
        match kind {
            "agent_message_chunk" => {
                if let Some(text) = chunk_text(update) {
                    self.append_message(message_id(update), &text)?;
                }
            }
            "agent_message" => {
                let id = message_id(update);
                match update.get("content") {
                    None => {}
                    Some(Value::Null) => {
                        self.message_mut(id)?.clear();
                    }
                    Some(content) => {
                        let text = full_text(content);
                        self.replace_message(id, &text)?;
                    }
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
        truncate_chars(&mut line, NOTICE_LIMIT_BYTES);
        if !self.notices.iter().any(|existing| existing == &line) {
            self.notices.push(line);
        }
    }

    fn replace_message(&mut self, id: &str, part: &str) -> anyhow::Result<()> {
        if part.is_empty() && !self.messages.contains_key(id) {
            return Ok(());
        }
        let other_len = self
            .messages
            .iter()
            .filter(|(message_id, _)| message_id.as_str() != id)
            .map(|(_, message)| message.len() + 1)
            .sum::<usize>();
        let mut truncated = self.truncated;
        let message = self.message_mut(id)?;
        message.clear();
        append_bounded(message, part, &mut truncated, other_len);
        self.truncated = truncated;
        Ok(())
    }

    fn append_message(&mut self, id: &str, part: &str) -> anyhow::Result<()> {
        if part.is_empty() {
            return Ok(());
        }
        let other_len = self
            .messages
            .iter()
            .filter(|(message_id, _)| message_id.as_str() != id)
            .map(|(_, message)| message.len() + 1)
            .sum::<usize>();
        let mut truncated = self.truncated;
        let message = self.message_mut(id)?;
        append_bounded(message, part, &mut truncated, other_len);
        self.truncated = truncated;
        Ok(())
    }

    fn message_mut(&mut self, id: &str) -> anyhow::Result<&mut String> {
        anyhow::ensure!(
            id.len() <= MAX_MESSAGE_ID_BYTES,
            "agent message id exceeds the local size limit"
        );
        if !self.messages.contains_key(id) {
            anyhow::ensure!(
                self.messages.len() < MAX_STREAM_MESSAGES,
                "agent message stream limit exceeded"
            );
            self.order.push(id.to_owned());
            self.messages.insert(id.to_owned(), String::new());
        }
        Ok(self
            .messages
            .get_mut(id)
            .unwrap_or_else(|| unreachable!("message inserted")))
    }

    fn joined_text(&self) -> String {
        let mut text = String::new();
        for id in &self.order {
            let Some(message) = self.messages.get(id) else {
                continue;
            };
            if message.is_empty() {
                continue;
            }
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(message);
        }
        if self.truncated {
            text.push_str(TRUNCATION_MARKER);
        }
        text
    }
}

fn truncate_chars(text: &mut String, limit: usize) {
    if text.len() <= limit {
        return;
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
}

fn append_bounded(text: &mut String, part: &str, truncated: &mut bool, other_len: usize) {
    let content_limit = ANSWER_LIMIT_BYTES.saturating_sub(TRUNCATION_MARKER.len());
    if part.is_empty() || *truncated {
        return;
    }
    if text.len() + other_len >= content_limit {
        *truncated = true;
        return;
    }
    let remaining = content_limit - text.len() - other_len;
    if part.len() <= remaining {
        text.push_str(part);
        return;
    }
    let mut end = remaining;
    while !part.is_char_boundary(end) {
        end -= 1;
    }
    text.push_str(&part[..end]);
    *truncated = true;
}


fn scoped_answer_broker(
    sender: &ProjectionSender,
    scope: uuid::Uuid,
    origin: String,
    review_router: Option<std::sync::Arc<dyn DecisionReviewRouter>>,
) -> Option<crate::approvals::DecisionBroker> {
    sender
        .broker
        .as_ref()
        .map(|broker| broker.scoped_with_origin(scope, origin))
        .map(|broker| match review_router {
            Some(router) => broker.with_review_router(router),
            None => broker,
        })
}

struct AnswerFinish<'a> {
    sender: &'a ProjectionSender,
    scope: &'a str,
    flush_meta: &'a ProjectionMeta,
    stream_filtered: bool,
    live_filter: std::sync::Arc<std::sync::Mutex<FallbackStreamFilter>>,
    collector: std::sync::Arc<std::sync::Mutex<AnswerCollector>>,
    secrets: &'a [String],
    require_non_empty: bool,
}

async fn finish_answer(request: AnswerFinish<'_>) -> anyhow::Result<String> {
    let AnswerFinish {
        sender,
        scope,
        flush_meta,
        stream_filtered,
        live_filter,
        collector,
        secrets,
        require_non_empty,
    } = request;
    if stream_filtered {
        let flushed = {
            let mut filter = live_filter
                .lock()
                .map_err(|_| anyhow::anyhow!("answer stream filter poisoned"))?;
            filter.flush()
        };
        for (stream, message_id, text) in flushed {
            let update = serde_json::json!({
                "sessionUpdate":stream.update_kind(),
                "messageId":message_id,
                "content":{"type":"text","text":text}
            });
            publish_active(sender, scoped_with_meta(scope, flush_meta, update)).await?;
        }
    }
    let mut guard = collector
        .lock()
        .map_err(|_| anyhow::anyhow!("answer collector poisoned"))?;
    let collected = std::mem::take(&mut *guard);
    let failure_context = collected.failure_context();
    let answer = redact_text(&collected.into_text(), secrets);
    if require_non_empty && answer.trim().is_empty() {
        match failure_context {
            Some(context) => {
                anyhow::bail!("orchestration answer was empty; harness reported: {context}")
            }
            None => anyhow::bail!("orchestration answer was empty"),
        }
    }
    Ok(answer)
}
