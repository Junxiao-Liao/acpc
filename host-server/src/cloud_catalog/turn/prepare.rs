use axum::http::StatusCode;

use crate::cloud_catalog::chat_turns::live_turns::LiveTurn;
use crate::cloud_catalog::chat_turns::{budget, compaction, context, derived};
use crate::cloud_catalog::store::SummaryCommit;
use crate::cloud_catalog::strings::{
    HOSTED_CHAT_CONTEXT_EXCEEDS_CAPACITY, HOSTED_CHAT_INPUT_EXCEEDS_CAPACITY,
    HOSTED_COMPACTION_NO_PROGRESS,
};
use crate::cloud_catalog::turn::TurnStop;
use crate::cloud_catalog::turn::project_notes::{FittedNotes, Note, fit_notes, may_fit_whole};
use crate::cloud_catalog::turn_payload;
use crate::hosted_runtime::HostedRuntime;
use crate::{ApiError, DetailedError};

const COMPACTION_BATCH: usize = 4;

pub(super) struct PromptPlan {
    pub prompt: String,
    pub notice: Option<String>,
    pub summary: Option<SummaryCommit>,
}

struct CompactionContext<'a> {
    runtime: &'a HostedRuntime,
    target: &'a crate::hosted_runtime::Target,
    model_budget: &'a crate::hosted_runtime::ModelBudget,
    snapshot: &'a context::TurnSnapshot,
    notes: &'a [Note],
    user_text: &'a str,
    stop: &'a TurnStop,
}

impl CompactionContext<'_> {
    fn build_prompt(&self, summary: Option<&str>, start: usize) -> Result<String, ApiError> {
        turn_payload::build(
            &self.snapshot.instructions,
            self.notes,
            summary,
            self.snapshot
                .exchanges
                .get(start.min(self.snapshot.exchanges.len())..)
                .unwrap_or(&[]),
            self.user_text,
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
            stop: self.stop,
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
    pub live: &'a LiveTurn,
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
        live,
    } = request;
    let whole = CompactionContext {
        runtime,
        target,
        model_budget,
        snapshot,
        notes: &snapshot.notes,
        user_text,
        stop: &live.stop,
    };
    let stored = snapshot.summary.as_ref().map(|it| it.summary.as_str());
    if may_fit_whole(model_budget, &snapshot.notes)
        && let Some(prompt) = fitting_prompt(&whole, stored).await?
    {
        return Ok(PromptPlan {
            prompt,
            notice: None,
            summary: None,
        });
    }
    let FittedNotes { notes, notice } = fit_notes(model_budget, &snapshot.notes, |notes| {
        turn_payload::build(&snapshot.instructions, notes, None, &[], user_text)
    })
    .await?;
    let ctx = CompactionContext {
        notes: &notes,
        ..whole
    };
    ensure_message_fits(&ctx).await?;
    if notice.is_some()
        && let Some(prompt) = fitting_prompt(&ctx, stored).await?
    {
        return Ok(PromptPlan {
            prompt,
            notice,
            summary: None,
        });
    }
    if snapshot.exchanges.is_empty() {
        return Err(message_too_long().into());
    }
    live.status("compacting");
    let mut summary = stored.map(str::to_owned);
    let (prompt, covered) = Box::pin(compaction_loop(&ctx, &mut summary)).await?;
    budget::ensure_fits(model_budget, &prompt).await?;
    let summary = summary
        .and_then(|summary| summary_commit(snapshot, covered, summary))
        .ok_or(ApiError(
            StatusCode::PAYLOAD_TOO_LARGE,
            HOSTED_COMPACTION_NO_PROGRESS,
        ))?;
    Ok(PromptPlan {
        prompt,
        notice,
        summary: Some(summary),
    })
}

async fn fitting_prompt(
    ctx: &CompactionContext<'_>,
    summary: Option<&str>,
) -> Result<Option<String>, ApiError> {
    let prompt = ctx.build_prompt(summary, 0)?;
    let fits = budget::fits(ctx.model_budget, &prompt).await?;
    Ok(fits.then_some(prompt))
}

async fn ensure_message_fits(ctx: &CompactionContext<'_>) -> Result<(), ApiError> {
    let request = ctx.build_prompt(None, ctx.snapshot.exchanges.len())?;
    if budget::fits(ctx.model_budget, &request).await? {
        Ok(())
    } else {
        Err(message_too_long())
    }
}

fn message_too_long() -> ApiError {
    ApiError(
        StatusCode::PAYLOAD_TOO_LARGE,
        HOSTED_CHAT_INPUT_EXCEEDS_CAPACITY,
    )
}

fn summary_commit(
    snapshot: &context::TurnSnapshot,
    covered: usize,
    summary: String,
) -> Option<SummaryCommit> {
    let covered_seq = snapshot.exchanges.get(covered.checked_sub(1)?)?.end_seq;
    Some(SummaryCommit {
        harness: snapshot.choice.harness.clone(),
        model: snapshot.choice.model.clone(),
        covered_seq,
        content_revision_hash: derived::content_revision_hash(
            &snapshot.instructions,
            &snapshot.notes,
            covered_seq,
        ),
        budget_profile_hash: snapshot.budget_profile_hash.clone(),
        budget_context_tokens: snapshot.budget.context_tokens,
        budget_reserve_tokens: snapshot.budget.reserve_tokens,
        summary,
    })
}

async fn compaction_loop(
    ctx: &CompactionContext<'_>,
    summary: &mut Option<String>,
) -> Result<(String, usize), DetailedError> {
    let model = &ctx.snapshot.choice.model;
    let effort = ctx.snapshot.choice.effort.as_deref();
    let mut covered = 0;
    let mut batch = COMPACTION_BATCH;
    let prompt = loop {
        if covered >= ctx.snapshot.exchanges.len() {
            return Err(ApiError(
                StatusCode::PAYLOAD_TOO_LARGE,
                HOSTED_CHAT_CONTEXT_EXCEEDS_CAPACITY,
            )
            .into());
        }
        let end = compaction_end(&ctx.snapshot.exchanges, covered, batch, ctx.model_budget).await?;
        let prior = summary.clone();
        match Box::pin(ctx.summarize(model, prior.as_deref(), covered, end, effort)).await {
            Ok(next) => {
                let mut selected_summary = next.clone();
                let mut selected_end = end;
                let mut candidate = ctx.build_prompt(Some(&selected_summary), selected_end)?;
                if budget::fits(ctx.model_budget, &candidate).await? {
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
                        let refined_candidate = ctx.build_prompt(Some(&refined), refined_end)?;
                        if budget::fits(ctx.model_budget, &refined_candidate).await? {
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

async fn compaction_end(
    exchanges: &[context::Exchange],
    covered: usize,
    batch: usize,
    model_budget: &crate::hosted_runtime::ModelBudget,
) -> Result<usize, ApiError> {
    let available = budget::token_room(model_budget).max(1);
    let mut end = covered;
    let mut tokens = 0usize;
    while end < exchanges.len() && end - covered < batch {
        let Some(exchange) = exchanges.get(end) else {
            break;
        };
        let encoded = exchange.as_quotation().to_string();
        let cost = budget::count_tokens(model_budget, &encoded).await?;
        if end != covered && tokens.saturating_add(cost) > available {
            break;
        }
        tokens = tokens.saturating_add(cost);
        end += 1;
    }
    Ok(end.max(covered + 1).min(exchanges.len()))
}
