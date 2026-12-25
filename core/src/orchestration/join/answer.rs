use acpc_protocol::orchestration::Tier;
use anyhow::ensure;
use serde_json::Value;

use crate::approvals::review_routing::DecisionReviewRouter;
use crate::orchestration::answer_text::{AnswerCollector, end_of_text};
use crate::orchestration::messages::REPORT_LIMIT_BYTES;
use crate::orchestration::projection::{
    ProjectionMeta, ProjectionSender, publish_active, publish_usage, scoped_with_meta,
};
use crate::orchestration::stream_filter::FallbackStreamFilter;
use crate::orchestration::usage_update::UsagePatch;
use crate::research::ResearchHandle;
use crate::session::{PromptSteering, Session};

pub(crate) use crate::orchestration::redaction::{redact_text, redact_update};

use crate::turn_queue::TurnOutcome;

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
    pub(crate) fn into_report(self) -> anyhow::Result<String> {
        self.into_non_empty_text()
            .map(|text| end_of_text(&text, REPORT_LIMIT_BYTES).into_owned())
    }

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
        for (message_id, text) in flushed {
            let message_id = (!message_id.is_empty())
                .then(|| ("messageId".to_owned(), serde_json::json!(message_id)));
            let update: serde_json::Map<_, _> = [
                (
                    "sessionUpdate".to_owned(),
                    serde_json::json!("agent_message_chunk"),
                ),
                (
                    "content".to_owned(),
                    serde_json::json!({"type":"text","text":text}),
                ),
            ]
            .into_iter()
            .chain(message_id)
            .collect();
            publish_active(sender, scoped_with_meta(scope, flush_meta, update.into())).await?;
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
