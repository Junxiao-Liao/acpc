use std::future::Future;
use std::sync::{Arc, Mutex};

use acpc_core::orchestration::AnswerCollector;
use acpc_protocol::events::{Event, SessionEvent};
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Extension, Json, Path, State};
use axum::http::{HeaderMap, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::chat_turns::{budget, compaction, context, derived};
use super::store::{CloudCatalog, SummaryCommit, TurnCommitMeta};
use super::strings::{
    HOSTED_CHAT_ATTEMPT_SERVER_SHUTDOWN, HOSTED_CHAT_CAPACITY_NOT_CONFIGURED,
    HOSTED_CHAT_CONTEXT_EXCEEDS_CAPACITY, HOSTED_CHAT_INPUT_EXCEEDS_CAPACITY,
    HOSTED_CHAT_RUNTIME_UNAVAILABLE, HOSTED_CHAT_TURN_FAILED, HOSTED_COMPACTION_NO_PROGRESS,
    INVALID_CHAT_TURN, REQUESTED_HOSTED_TARGET_UNAVAILABLE, REQUESTED_MODEL_UNAVAILABLE_FOR_TARGET,
};
use super::turn_admission::{TurnAdmission, TurnPermit};
use super::turn_payload;
use crate::ApiError;
use crate::extract::{json_body, path_value};
use crate::hosted_auth::{self, HostedAuth};
use crate::hosted_runtime::{HostedRuntime, WorkspaceLease};
use crate::mutation::commit;

const MAX_CAPTURED_ACTIVITY_UPDATES: usize = 64;
const COMPACTION_BATCH: usize = 4;
const PREVIEW_LIMIT: usize = 64 * 1024;

pub(crate) type TurnProgress = Arc<dyn Fn(&str, Option<&str>) + Send + Sync>;

pub(crate) struct DurableTurn {
    pub events: Vec<SessionEvent>,
}

#[derive(Clone)]
pub(crate) struct TurnIdentity {
    pub request_id: Option<Uuid>,
    pub turn_id: Uuid,
}

impl TurnIdentity {
    pub(crate) fn fresh(request_id: Option<Uuid>) -> Self {
        Self {
            request_id,
            turn_id: Uuid::new_v4(),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TurnInput {
    text: String,
    after_seq: i64,
    #[serde(default)]
    request_id: Option<Uuid>,
}

pub(super) async fn submit(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    Extension(admission): Extension<TurnAdmission>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<TurnInput>, JsonRejection>,
) -> Result<Json<Vec<SessionEvent>>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let body = json_body(body)?;
    if body.text.trim().is_empty() || body.after_seq < 0 {
        return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_CHAT_TURN));
    }
    let committed = super::chat_turns::attempts::submit_attempt(
        auth,
        catalog,
        admission,
        owner,
        id,
        body.text,
        body.after_seq,
        body.request_id,
    )
    .await?;
    Ok(Json(committed.events))
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn execute_durable_turn(
    auth: HostedAuth,
    catalog: CloudCatalog,
    _admission: TurnAdmission,
    owner: String,
    id: Uuid,
    user_text: String,
    after_seq: i64,
    identity: TurnIdentity,
    permit: TurnPermit,
    progress: Option<TurnProgress>,
    shutdown: CancellationToken,
) -> Result<DurableTurn, ApiError> {
    commit(async move {
        let _permit = permit;
        if shutdown.is_cancelled() {
            return Err(server_shutdown_error());
        }
        let runtime = auth
            .runtime
            .as_ref()
            .ok_or(ApiError(
                StatusCode::SERVICE_UNAVAILABLE,
                HOSTED_CHAT_RUNTIME_UNAVAILABLE,
            ))?
            .clone();
        if !runtime.has_targets() {
            return Err(ApiError(
                StatusCode::PAYLOAD_TOO_LARGE,
                HOSTED_CHAT_CAPACITY_NOT_CONFIGURED,
            ));
        }
        let lease = runtime.acquire_workspace(id).await?;
        let snapshot = context::turn_snapshot(&catalog, &runtime, &owner, id, after_seq).await?;
        let (_, target) = runtime
            .target(Some(&snapshot.choice.harness))
            .map_err(|_| ApiError(StatusCode::CONFLICT, REQUESTED_HOSTED_TARGET_UNAVAILABLE))?;
        let target = target.clone();
        let model_budget = target
            .models
            .get(&snapshot.choice.model)
            .cloned()
            .ok_or(ApiError(
                StatusCode::CONFLICT,
                REQUESTED_MODEL_UNAVAILABLE_FOR_TARGET,
            ))?;
        let plan = prepare_prompt(
            &runtime,
            &target,
            &model_budget,
            &snapshot,
            &user_text,
            progress.as_ref(),
            &shutdown,
        )
        .await?;
        if let Some(progress) = &progress {
            progress("starting", None);
        }
        let (text, activities, native_id) = run_prompt(
            runtime,
            &target,
            &snapshot.choice.model,
            plan.prompt,
            lease.as_ref(),
            progress.clone(),
            shutdown.clone(),
            TurnControls {
                effort: snapshot.choice.effort.as_deref(),
                discovery: Some((&catalog, &snapshot.choice.harness)),
            },
        )
        .await?;
        if text.trim().is_empty() {
            return Err(runtime_error());
        }
        if let Some(progress) = &progress {
            progress("saving", Some(&text));
        }
        let turn_id = identity.turn_id;
        let mut events = Vec::with_capacity(3 + activities.len());
        events.push(Event::PromptSubmitted {
            text: user_text,
            turn_id: Some(turn_id),
            source_turn_id: None,
            steered: false,
        });
        for update in activities {
            events.push(Event::AgentUpdate { update });
        }
        events.push(Event::AgentUpdate {
            update: json!({"sessionUpdate":"agent_message_chunk","messageId":turn_id,"content":{"type":"text","text":text}}),
        });
        events.push(Event::PromptFinished {
            turn_id: Some(turn_id),
        });
        let events = catalog
            .commit_turn(
                owner,
                id,
                after_seq,
                events,
                TurnCommitMeta {
                    turn_id,
                    harness: snapshot.choice.harness,
                    model: snapshot.choice.model,
                    native_session_id: native_id,
                    request_id: identity.request_id,
                    summary: plan.summary,
                },
            )
            .await?;
        Ok(DurableTurn { events })
    })
    .await
}

struct PromptPlan {
    prompt: String,
    summary: Option<SummaryCommit>,
}

async fn prepare_prompt(
    runtime: &HostedRuntime,
    target: &crate::hosted_runtime::Target,
    model_budget: &crate::hosted_runtime::ModelBudget,
    snapshot: &context::TurnSnapshot,
    user_text: &str,
    progress: Option<&TurnProgress>,
    shutdown: &CancellationToken,
) -> Result<PromptPlan, ApiError> {
    if shutdown.is_cancelled() {
        return Err(server_shutdown_error());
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
            ));
        }
        return Err(error);
    }
    let mut summary = snapshot
        .summary
        .as_ref()
        .map(|record| record.summary.clone());
    let build = |summary: Option<&str>, start: usize| {
        turn_payload::build(
            &snapshot.instructions,
            &snapshot.notes,
            summary,
            &snapshot.exchanges[start.min(snapshot.exchanges.len())..],
            user_text,
        )
    };
    let initial = build(summary.as_deref(), 0)?;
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
        ));
    }
    if let Some(progress) = progress {
        progress("compacting", None);
    }
    let mut covered = 0;
    let mut batch = COMPACTION_BATCH;
    let prompt = loop {
        if shutdown.is_cancelled() {
            return Err(server_shutdown_error());
        }
        if covered >= snapshot.exchanges.len() {
            return Err(ApiError(
                StatusCode::PAYLOAD_TOO_LARGE,
                HOSTED_CHAT_CONTEXT_EXCEEDS_CAPACITY,
            ));
        }
        let end = compaction_end(&snapshot.exchanges, covered, batch, model_budget)?;
        let prior = summary.clone();
        match compaction::summarize(
            runtime,
            target,
            &snapshot.choice.model,
            model_budget,
            prior.as_deref(),
            &snapshot.exchanges[covered..end],
            snapshot.choice.effort.as_deref(),
            shutdown,
        )
        .await
        {
            Ok(next) => {
                let mut selected_summary = next.clone();
                let mut selected_end = end;
                let mut candidate = build(Some(&selected_summary), selected_end)?;
                if budget::fits(model_budget, &candidate)? {
                    for width in 1..(end - covered) {
                        let refined_end = covered + width;
                        let refined = compaction::summarize(
                            runtime,
                            target,
                            &snapshot.choice.model,
                            model_budget,
                            prior.as_deref(),
                            &snapshot.exchanges[covered..refined_end],
                            snapshot.choice.effort.as_deref(),
                            shutdown,
                        )
                        .await?;
                        let refined_candidate = build(Some(&refined), refined_end)?;
                        if budget::fits(model_budget, &refined_candidate)? {
                            selected_summary = refined;
                            selected_end = refined_end;
                            candidate = refined_candidate;
                            break;
                        }
                    }
                    summary = Some(selected_summary);
                    covered = selected_end;
                    break candidate;
                }
                summary = Some(next);
                covered = end;
            }
            Err(error) if error.0 == StatusCode::PAYLOAD_TOO_LARGE && end - covered > 1 => {
                batch = (end - covered - 1).max(1);
            }
            Err(error) if error.0 == StatusCode::PAYLOAD_TOO_LARGE => {
                return Err(ApiError(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    HOSTED_COMPACTION_NO_PROGRESS,
                ));
            }
            Err(error) => return Err(error),
        }
    };
    if covered == 0 {
        return Err(ApiError(
            StatusCode::PAYLOAD_TOO_LARGE,
            HOSTED_COMPACTION_NO_PROGRESS,
        ));
    }
    budget::ensure_fits(model_budget, &prompt)?;
    let summary_text = summary.ok_or(ApiError(
        StatusCode::PAYLOAD_TOO_LARGE,
        HOSTED_COMPACTION_NO_PROGRESS,
    ))?;
    Ok(PromptPlan {
        prompt,
        summary: Some({
            let covered_seq = snapshot.exchanges[covered - 1].end_seq;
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
        let exchange = &exchanges[end];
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

pub(crate) async fn capture_effort_options(
    session: &acpc_core::Session,
    discovery: Option<(&CloudCatalog, &str)>,
) {
    let Some((catalog, harness)) = discovery else {
        return;
    };
    let Some(model) = session.controls().current_model.clone() else {
        return;
    };
    let Some(option) = session.controls().thought_level_option() else {
        return;
    };
    let Some(options) = option.select_options() else {
        return;
    };
    if options.is_empty() {
        return;
    }
    let current = option.current_value_str().map(str::to_owned);
    let encoded = match serde_json::to_string(
        &options
            .iter()
            .map(|choice| json!({"value": choice.value, "name": choice.name}))
            .collect::<Vec<_>>(),
    ) {
        Ok(encoded) => encoded,
        Err(_) => return,
    };
    let _ = catalog
        .save_effort_options(harness, &model, &encoded, current.as_deref())
        .await;
}

struct TurnControls<'a> {
    effort: Option<&'a str>,
    discovery: Option<(&'a CloudCatalog, &'a str)>,
}

async fn run_prompt(
    runtime: HostedRuntime,
    target: &crate::hosted_runtime::Target,
    model: &str,
    prompt: String,
    lease: Option<&WorkspaceLease>,
    progress: Option<TurnProgress>,
    shutdown: CancellationToken,
    controls: TurnControls<'_>,
) -> Result<(String, Vec<Value>, String), ApiError> {
    let mut session = runtime
        .start_target(target, model, lease, false)
        .await
        .map_err(|_| runtime_error())?;
    if let Some(effort) = controls.effort {
        acpc_core::apply_thought_level_if_available(&mut session, effort).await;
    }
    capture_effort_options(&session, controls.discovery).await;
    let native_id = session.native_id.clone();
    if let Some(progress) = &progress {
        progress("generating", None);
    }
    let answer = Arc::new(Mutex::new(AnswerCollector::default()));
    let activities = Arc::new(Mutex::new(Vec::<Value>::new()));
    let collector = Arc::clone(&answer);
    let activity_sink = Arc::clone(&activities);
    let collect = async move |update: Value| {
        let kind = update
            .get("sessionUpdate")
            .and_then(Value::as_str)
            .unwrap_or("");
        if matches!(
            kind,
            "tool_call" | "tool_call_update" | "subagent_update" | "usage_update"
        ) {
            let mut list = activity_sink
                .lock()
                .map_err(|_| anyhow::anyhow!("activity collector unavailable"))?;
            if list.len() < MAX_CAPTURED_ACTIVITY_UPDATES {
                list.push(update.clone());
            }
        }
        let mut collector = collector
            .lock()
            .map_err(|_| anyhow::anyhow!("answer collector unavailable"))?;
        collector.push(&update)?;
        if matches!(kind, "agent_message_chunk" | "agent_message")
            && let Some(progress) = &progress
        {
            collector.with_text(|text| progress("generating", Some(bound_text(text))));
        }
        Ok(())
    };
    let response: std::pin::Pin<
        Box<dyn Future<Output = anyhow::Result<acpc_core::turn_queue::TurnOutcome>> + Send + '_>,
    > = Box::pin(session.prompt_controlled(&prompt, None, shutdown.clone(), collect));
    let result = response.await;
    let cancelled = shutdown.is_cancelled();
    session.shutdown().await;
    if cancelled {
        return Err(server_shutdown_error());
    }
    let outcome = result.map_err(|_| runtime_error())?;
    if outcome != acpc_core::turn_queue::TurnOutcome::Finished {
        return Err(runtime_error());
    }
    let answer = Arc::into_inner(answer)
        .ok_or_else(runtime_error)?
        .into_inner()
        .map_err(|_| runtime_error())?;
    let captured = Arc::into_inner(activities)
        .ok_or_else(runtime_error)?
        .into_inner()
        .map_err(|_| runtime_error())?;
    Ok((answer.into_text(), captured, native_id))
}

fn bound_text(text: &str) -> &str {
    if text.len() <= PREVIEW_LIMIT {
        return text;
    }
    let mut end = PREVIEW_LIMIT;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn runtime_error() -> ApiError {
    ApiError(StatusCode::BAD_GATEWAY, HOSTED_CHAT_TURN_FAILED)
}

fn server_shutdown_error() -> ApiError {
    ApiError(
        StatusCode::SERVICE_UNAVAILABLE,
        HOSTED_CHAT_ATTEMPT_SERVER_SHUTDOWN,
    )
}
