use acpc_core::turn_queue::TurnOutcome;
use axum::http::StatusCode;
use serde_json::json;

use crate::cloud_catalog::chat_turns::context::Exchange;
use crate::cloud_catalog::strings::{
    HOSTED_COMPACTION_FAILED, HOSTED_COMPACTION_NO_PROGRESS, HOSTED_COMPACTION_RUNTIME_FAILED,
    HOSTED_PROMPT_TEMPLATE_INVALID,
};
use crate::cloud_catalog::turn::{TurnStop, run_prompt};
use crate::hosted_runtime::HostedRuntime;
use crate::hosted_runtime::{AgentStart, ModelBudget, Target};
use crate::{ApiError, DetailedError};

const COMPACTION_SUMMARIZE: &str = include_str!("../../../prompts/cloud/compaction_summarize.md");

pub(crate) struct SummarizeRequest<'a> {
    pub runtime: &'a HostedRuntime,
    pub target: &'a Target,
    pub model: &'a str,
    pub budget: &'a ModelBudget,
    pub prior: Option<&'a str>,
    pub exchanges: &'a [Exchange],
    pub effort: Option<&'a str>,
    pub stop: &'a TurnStop,
}

pub(crate) async fn summarize(request: SummarizeRequest<'_>) -> Result<String, DetailedError> {
    let SummarizeRequest {
        runtime,
        target,
        model,
        budget,
        prior,
        exchanges,
        effort,
        stop,
    } = request;
    if exchanges.is_empty() {
        return Err(ApiError(StatusCode::CONFLICT, HOSTED_COMPACTION_NO_PROGRESS).into());
    }
    let quoted: Vec<_> = exchanges.iter().map(Exchange::as_quotation).collect();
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
    crate::cloud_catalog::chat_turns::budget::ensure_fits(budget, &prompt).await?;
    let start = runtime.start(AgentStart::with_model(target, model));
    let mut session = stop
        .or_done(Box::pin(start))
        .await
        .map_err(|_| ApiError(StatusCode::BAD_GATEWAY, HOSTED_COMPACTION_FAILED))?
        .map_err(|error| compaction_failed(HOSTED_COMPACTION_RUNTIME_FAILED, &error))?;
    if let Some(effort) = effort {
        acpc_core::apply_thought_level_if_available(&mut session, effort).await;
    }
    let reply = Box::pin(run_prompt(&mut session, &prompt, None, stop, |_| {})).await;
    session.shutdown().await;
    let outcome = reply
        .outcome
        .map_err(|error| compaction_failed(HOSTED_COMPACTION_FAILED, &error))?;
    if outcome != TurnOutcome::Finished || reply.text.trim().is_empty() {
        return Err(ApiError(StatusCode::BAD_GATEWAY, HOSTED_COMPACTION_FAILED).into());
    }
    Ok(reply.text)
}

fn compaction_failed(failure: &str, error: &anyhow::Error) -> DetailedError {
    DetailedError::because(StatusCode::BAD_GATEWAY, failure, format!("{error:#}"))
}
