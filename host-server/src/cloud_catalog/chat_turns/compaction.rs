use std::sync::{Arc, Mutex};

use acpc_core::orchestration::AnswerCollector;
use axum::http::StatusCode;
use serde_json::json;

use crate::ApiError;
use crate::cloud_catalog::chat_turns::context::Exchange;
use crate::cloud_catalog::strings::{
    HOSTED_COMPACTION_FAILED, HOSTED_COMPACTION_NO_PROGRESS, HOSTED_COMPACTION_RUNTIME_FAILED,
    HOSTED_PROMPT_TEMPLATE_INVALID,
};
use crate::hosted_runtime::HostedRuntime;
use crate::hosted_runtime::{ModelBudget, Target};

const COMPACTION_SUMMARIZE: &str = include_str!("../../../prompts/cloud/compaction_summarize.md");

pub(crate) async fn summarize(
    runtime: &HostedRuntime,
    target: &Target,
    model: &str,
    budget: &ModelBudget,
    prior: Option<&str>,
    exchanges: &[Exchange],
    effort: Option<&str>,
) -> Result<String, ApiError> {
    if exchanges.is_empty() {
        return Err(ApiError(
            StatusCode::CONFLICT,
            HOSTED_COMPACTION_NO_PROGRESS,
        ));
    }
    let quoted: Vec<_> = exchanges
        .iter()
        .map(|exchange| {
            json!({"user":exchange.user,"assistant":exchange.answer,"start_seq":exchange.start_seq,"end_seq":exchange.end_seq})
        })
        .collect();
    let payload =
        serde_json::to_string(&json!({"prior_summary":prior,"quoted_conversation":quoted}))
            .map_err(|_| {
                ApiError(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    HOSTED_PROMPT_TEMPLATE_INVALID,
                )
            })?;
    let prompt = acpc_core::prompts::render(
        "cloud/compaction_summarize.md",
        COMPACTION_SUMMARIZE,
        &[("payload", &payload)],
    )
    .map_err(|_| {
        ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            HOSTED_PROMPT_TEMPLATE_INVALID,
        )
    })?;
    crate::cloud_catalog::chat_turns::budget::ensure_fits(budget, &prompt)?;
    let mut session = runtime
        .start_target(target, model, None, false)
        .await
        .map_err(|_| ApiError(StatusCode::BAD_GATEWAY, HOSTED_COMPACTION_RUNTIME_FAILED))?;
    if let Some(effort) = effort {
        acpc_core::apply_thought_level_if_available(&mut session, effort).await;
    }
    let answer = Arc::new(Mutex::new(AnswerCollector::default()));
    let collector = Arc::clone(&answer);
    let result = session
        .prompt(&prompt, async move |update| {
            collector
                .lock()
                .map_err(|_| anyhow::anyhow!("answer collector unavailable"))?
                .push(&update)
        })
        .await;
    session.shutdown().await;
    result.map_err(|_| ApiError(StatusCode::BAD_GATEWAY, HOSTED_COMPACTION_FAILED))?;
    let answer = Arc::into_inner(answer)
        .and_then(|answer| answer.into_inner().ok())
        .map(|collector| collector.into_text())
        .unwrap_or_default();
    if answer.trim().is_empty() {
        return Err(ApiError(StatusCode::BAD_GATEWAY, HOSTED_COMPACTION_FAILED));
    }
    Ok(answer)
}
