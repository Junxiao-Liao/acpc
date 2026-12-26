use acpc_protocol::orchestration::Tier;
use anyhow::ensure;
use serde_json::{Value, json};

use crate::approvals::review_routing::DecisionReviewRouter;
use crate::orchestration::message_content::{
    MAX_MESSAGE_ID_BYTES, MAX_STREAM_MESSAGES, chunk_text, full_text, message_id,
};
use crate::orchestration::projection::{
    ProjectionMeta, ProjectionSender, publish_active, publish_usage, scoped_with_meta,
};
use crate::orchestration::stream_filter::FallbackStreamFilter;
use crate::orchestration::usage_update::UsagePatch;
use crate::research::ResearchHandle;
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
    pub review_router: Option<std::sync::Arc<dyn DecisionReviewRouter>>,
    pub steering: Option<&'a mut PromptSteering>,
    pub research: Option<(ResearchHandle, Option<&'a str>)>,
}

pub(crate) struct Answer {
    pub text: String,
    failure_context: Option<String>,
}

impl Answer {
    pub(crate) fn into_non_empty_text(self) -> anyhow::Result<String> {
        if !self.text.trim().is_empty() {
            return Ok(self.text);
        }
        match self.failure_context {
            Some(context) => {
                anyhow::bail!("the agent's answer was empty; harness reported: {context}")
            }
            None => anyhow::bail!("the agent's answer was empty"),
        }
    }
}

pub(crate) async fn collect_answer(request: AnswerCollection<'_>) -> anyhow::Result<Answer> {
    let AnswerCollection {
        session,
        prompt,
        scope,
        sender,
        meta,
        secrets,
        fallback_enabled,
        review_router,
        steering,
        research,
    } = request;
    let collector = std::sync::Arc::new(std::sync::Mutex::new(AnswerCollector::default()));
    let research = research.map(|(handle, worker)| (handle, worker.map(str::to_owned)));
    let stream_filtered = fallback_enabled || secrets.iter().any(|secret| !secret.is_empty());
    let live_filter = std::sync::Arc::new(std::sync::Mutex::new(FallbackStreamFilter::new(
        secrets.clone(),
        fallback_enabled,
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
    let now_working = json!({"sessionUpdate":"state_update","state":"running"});
    publish_active(sender, scoped_with_meta(scope, &meta, now_working)).await?;
    let leads_research = matches!(research, Some((_, None)));
    let origin = match meta.worker_name.as_deref() {
        Some(name) if leads_research => name.to_owned(),
        Some(worker) if meta.tier != Tier::Lead => format!("{} · {worker}", meta.tier.label()),
        _ => meta.tier.label().to_owned(),
    };
    let scoped_broker = scoped_answer_broker(sender, session.scope, origin, review_router);
    let steering_channels = steering.map(|pipe| crate::session::SteeringChannels {
        rx: &mut pipe.requests,
        tx: pipe.outcomes.clone(),
    });
    let outcome = Box::pin(session.prompt_controlled_with_steering(
        prompt,
        scoped_broker.as_ref(),
        sender.cancellation.clone(),
        async move |update| -> anyhow::Result<()> {
            let redacted = redact_update(&update, &collector_secrets);
            if let Some((research, worker)) = &research {
                research.tool_event(worker.as_deref(), &redacted).await;
            }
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
                    vec![redacted.clone()]
                };
                for shown in filtered {
                    publish_active(&sender_owned, scoped_with_meta(&scope_owned, &meta, shown))
                        .await?;
                }
            }
            let mut collector = collector_ref
                .lock()
                .map_err(|_| anyhow::anyhow!("answer collector poisoned"))?;
            collector.push(&redacted)
        },
        steering_channels,
    ))
    .await?;
    ensure!(
        outcome == TurnOutcome::Finished,
        "the agent's turn was cancelled"
    );
    finish_answer(AnswerFinish {
        sender,
        scope,
        flush_meta: &flush_meta,
        stream_filtered,
        live_filter,
        collector,
        secrets: &secrets,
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
    message_without_id_ended: bool,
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
                if let Some(text) = chunk_text(update).filter(|text| !text.is_empty()) {
                    let id = message_id(update);
                    if id.is_empty() {
                        self.start_new_line_after_ended_message()?;
                    }
                    self.append_message(id, &text)?;
                }
            }
            "agent_thought_chunk" | "agent_thought" | "tool_call" => {
                self.message_without_id_ended = true;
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

    fn start_new_line_after_ended_message(&mut self) -> anyhow::Result<()> {
        let ended = std::mem::take(&mut self.message_without_id_ended);
        let needs_new_line = self
            .messages
            .get("")
            .is_some_and(|text| !text.is_empty() && !text.ends_with('\n'));
        if ended && needs_new_line {
            self.append_message("", "\n")?;
        }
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
        Ok(self.messages.entry(id.to_owned()).or_default())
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
}

async fn finish_answer(request: AnswerFinish<'_>) -> anyhow::Result<Answer> {
    let AnswerFinish {
        sender,
        scope,
        flush_meta,
        stream_filtered,
        live_filter,
        collector,
        secrets,
    } = request;
    if stream_filtered {
        let flushed = {
            let mut filter = live_filter
                .lock()
                .map_err(|_| anyhow::anyhow!("answer stream filter poisoned"))?;
            filter.flush()
        };
        for update in flushed {
            publish_active(sender, scoped_with_meta(scope, flush_meta, update)).await?;
        }
    }
    let mut guard = collector
        .lock()
        .map_err(|_| anyhow::anyhow!("answer collector poisoned"))?;
    let collected = std::mem::take(&mut *guard);
    let failure_context = collected.failure_context();
    Ok(Answer {
        text: redact_text(&collected.into_text(), secrets),
        failure_context,
    })
}
