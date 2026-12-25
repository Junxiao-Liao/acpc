use axum::http::StatusCode;
use serde_json::json;
use tokio_util::sync::CancellationToken;

use crate::cloud_catalog::chat_turns::{budget, compaction, context, derived};
use crate::cloud_catalog::store::SummaryCommit;
use crate::cloud_catalog::strings::{
    HOSTED_CHAT_CONTEXT_EXCEEDS_CAPACITY, HOSTED_CHAT_INPUT_EXCEEDS_CAPACITY,
    HOSTED_COMPACTION_NO_PROGRESS,
};
use crate::cloud_catalog::turn::TurnProgress;
use crate::cloud_catalog::turn::server_shutdown_error;
use crate::cloud_catalog::turn_payload;
use crate::hosted_runtime::HostedRuntime;
use crate::{ApiError, DetailedError};

const COMPACTION_BATCH: usize = 4;

pub(super) struct PromptPlan {
    pub prompt: String,
    pub summary: Option<SummaryCommit>,
}

struct CompactionContext<'a> {
    runtime: &'a HostedRuntime,
    target: &'a crate::hosted_runtime::Target,
    model_budget: &'a crate::hosted_runtime::ModelBudget,
    snapshot: &'a context::TurnSnapshot,
    shutdown: &'a CancellationToken,
}

impl CompactionContext<'_> {
    fn build_prompt(
        &self,
        summary: Option<&str>,
        start: usize,
        user_text: &str,
    ) -> Result<String, ApiError> {
        turn_payload::build(
            &self.snapshot.instructions,
            &self.snapshot.notes,
            summary,
            self.snapshot
                .exchanges
                .get(start.min(self.snapshot.exchanges.len())..)
                .unwrap_or(&[]),
            user_text,
        )
    }

    async fn summarize(
        &self,
        model: &str,
        prior: Option<&str>,
        start: usize,
        end: usize,
        effort: Option<&str>,
    ) -> Result<String, DetailedError> {
        Box::pin(compaction::summarize(compaction::SummarizeRequest {
            runtime: self.runtime,
            target: self.target,
            model,
            budget: self.model_budget,
            prior,
            exchanges: self.snapshot.exchanges.get(start..end).unwrap_or(&[]),
            effort,
            shutdown: self.shutdown,
        }))
        .await
    }
}

pub(super) struct PreparePromptRequest<'a> {
    pub runtime: &'a HostedRuntime,
    pub target: &'a crate::hosted_runtime::Target,
    pub model_budget: &'a crate::hosted_runtime::ModelBudget,
    pub snapshot: &'a context::TurnSnapshot,
    pub user_text: &'a str,
    pub progress: Option<&'a TurnProgress>,
    pub shutdown: &'a CancellationToken,
}

pub(super) async fn prepare_prompt(
    request: PreparePromptRequest<'_>,
) -> Result<PromptPlan, DetailedError> {
    let PreparePromptRequest {
        runtime,
        target,
        model_budget,
        snapshot,
        user_text,
        progress,
        shutdown,
    } = request;
    if shutdown.is_cancelled() {
        return Err(server_shutdown_error().into());
    }
    let request_only = turn_payload::build(
        &snapshot.instructions,
        &snapshot.notes,
        None,
        &[],
        user_text,
    )?;
    if let Err(error) = budget::ensure_fits(model_budget, &request_only) {
        if error.0 == StatusCode::PAYLOAD_TOO_LARGE {
            return Err(ApiError(
                StatusCode::PAYLOAD_TOO_LARGE,
                HOSTED_CHAT_INPUT_EXCEEDS_CAPACITY,
            )
            .into());
        }
        return Err(error.into());
    }
    let ctx = CompactionContext {
        runtime,
        target,
        model_budget,
        snapshot,
        shutdown,
    };
    let mut summary = snapshot
        .summary
        .as_ref()
        .map(|record| record.summary.clone());
    let initial = ctx.build_prompt(summary.as_deref(), 0, user_text)?;
    if budget::fits(model_budget, &initial)? {
        return Ok(PromptPlan {
            prompt: initial,
            summary: None,
        });
    }
    if snapshot.exchanges.is_empty() {
        return Err(ApiError(
            StatusCode::PAYLOAD_TOO_LARGE,
            HOSTED_CHAT_INPUT_EXCEEDS_CAPACITY,
        )
        .into());
    }
    if let Some(progress) = progress {
        progress("compacting", None);
    }
    let (prompt, covered) = Box::pin(compaction_loop(&ctx, user_text, &mut summary)).await?;
    if covered == 0 {
        return Err(ApiError(StatusCode::PAYLOAD_TOO_LARGE, HOSTED_COMPACTION_NO_PROGRESS).into());
    }
    budget::ensure_fits(model_budget, &prompt)?;
    let summary_text = summary.ok_or(ApiError(
        StatusCode::PAYLOAD_TOO_LARGE,
        HOSTED_COMPACTION_NO_PROGRESS,
    ))?;
    Ok(PromptPlan {
        prompt,
        summary: Some({
            let covered_seq = snapshot
                .exchanges
                .get(covered.saturating_sub(1))
                .ok_or(ApiError(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    HOSTED_COMPACTION_NO_PROGRESS,
                ))?
                .end_seq;
            SummaryCommit {
                covered_seq,
                content_revision_hash: derived::content_revision_hash(
                    &snapshot.instructions,
                    &snapshot.notes,
                    covered_seq,
                ),
                budget_profile_hash: snapshot.budget_profile_hash.clone(),
                budget_context_tokens: snapshot.budget.context_tokens,
                budget_reserve_tokens: snapshot.budget.reserve_tokens,
                summary: summary_text,
            }
        }),
    })
}

async fn compaction_loop(
    ctx: &CompactionContext<'_>,
    user_text: &str,
    summary: &mut Option<String>,
) -> Result<(String, usize), DetailedError> {
    let model = &ctx.snapshot.choice.model;
    let effort = ctx.snapshot.choice.effort.as_deref();
    let mut covered = 0;
    let mut batch = COMPACTION_BATCH;
    let prompt = loop {
        if ctx.shutdown.is_cancelled() {
            return Err(server_shutdown_error().into());
        }
        if covered >= ctx.snapshot.exchanges.len() {
            return Err(ApiError(
                StatusCode::PAYLOAD_TOO_LARGE,
                HOSTED_CHAT_CONTEXT_EXCEEDS_CAPACITY,
            )
            .into());
        }
        let end = compaction_end(&ctx.snapshot.exchanges, covered, batch, ctx.model_budget)?;
        let prior = summary.clone();
        match Box::pin(ctx.summarize(model, prior.as_deref(), covered, end, effort)).await {
            Ok(next) => {
                let mut selected_summary = next.clone();
                let mut selected_end = end;
                let mut candidate =
                    ctx.build_prompt(Some(&selected_summary), selected_end, user_text)?;
                if budget::fits(ctx.model_budget, &candidate)? {
                    for width in 1..(end - covered) {
                        let refined_end = covered + width;
                        let refined = Box::pin(ctx.summarize(
                            model,
                            prior.as_deref(),
                            covered,
                            refined_end,
                            effort,
                        ))
                        .await?;
                        let refined_candidate =
                            ctx.build_prompt(Some(&refined), refined_end, user_text)?;
                        if budget::fits(ctx.model_budget, &refined_candidate)? {
                            selected_summary = refined;
                            selected_end = refined_end;
                            candidate = refined_candidate;
                            break;
                        }
                    }
                    *summary = Some(selected_summary);
                    covered = selected_end;
                    break candidate;
                }
                *summary = Some(next);
                covered = end;
            }
            Err(error) if error.0 == StatusCode::PAYLOAD_TOO_LARGE && end - covered > 1 => {
                batch = (end - covered - 1).max(1);
            }
            Err(error) if error.0 == StatusCode::PAYLOAD_TOO_LARGE => {
                return Err(
                    ApiError(StatusCode::PAYLOAD_TOO_LARGE, HOSTED_COMPACTION_NO_PROGRESS).into(),
                );
            }
            Err(error) => return Err(error),
        }
    };
    Ok((prompt, covered))
}

fn compaction_end(
    exchanges: &[context::Exchange],
    covered: usize,
    batch: usize,
    budget: &crate::hosted_runtime::ModelBudget,
) -> Result<usize, ApiError> {
    let available = budget
        .context_tokens
        .saturating_sub(budget.reserve_tokens)
        .max(1);
    let mut end = covered;
    let mut tokens = 0usize;
    while end < exchanges.len() && end - covered < batch {
        let Some(exchange) = exchanges.get(end) else {
            break;
        };
        let encoded = json!({"user":exchange.user,"assistant":exchange.answer,"start_seq":exchange.start_seq,"end_seq":exchange.end_seq}).to_string();
        let cost = budget::count_tokens(&budget.tokenizer, &encoded)?;
        if end != covered && tokens.saturating_add(cost) > available {
            break;
        }
        tokens = tokens.saturating_add(cost);
        end += 1;
    }
    Ok(end.max(covered + 1).min(exchanges.len()))
}
