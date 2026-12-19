use std::future::Future;
use std::sync::{Arc, Mutex};

use acpc_core::orchestration::AnswerCollector;
use acpc_protocol::capabilities::{ResearchDepth, format_research_command};
use acpc_protocol::events::{Event, SessionEvent};
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Extension, Json, Path, State};
use axum::http::{HeaderMap, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::chat_turns::{budget, compaction, context};
use super::records::ResearchEvidenceRecord;
use super::store::{CloudCatalog, SummaryCommit, TurnCommitMeta};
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
    pub evidence: Option<ResearchEvidenceRecord>,
}

#[derive(Clone)]
pub(crate) struct TurnIdentity {
    pub request_id: Option<Uuid>,
    pub turn_id: Uuid,
    pub evidence_id: Option<Uuid>,
}

impl TurnIdentity {
    pub(crate) fn fresh(request_id: Option<Uuid>, research: bool) -> Self {
        Self {
            request_id,
            turn_id: Uuid::new_v4(),
            evidence_id: research.then(Uuid::new_v4),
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ResearchInput {
    topic: String,
    depth: ResearchDepth,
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
        return Err(ApiError(StatusCode::BAD_REQUEST, "invalid chat turn"));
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
        None,
    )
    .await?;
    Ok(Json(committed.events))
}

pub(super) async fn submit_research(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    Extension(admission): Extension<TurnAdmission>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<ResearchInput>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let body = json_body(body)?;
    if body.topic.trim().is_empty() || body.after_seq < 0 {
        return Err(ApiError(StatusCode::BAD_REQUEST, "invalid research run"));
    }
    let prompt_text = format_research_command(body.depth, &body.topic);
    let committed = super::chat_turns::attempts::submit_attempt(
        auth,
        catalog,
        admission,
        owner,
        id,
        prompt_text,
        body.after_seq,
        body.request_id,
        Some((body.depth, body.topic.trim().to_owned())),
    )
    .await?;
    let evidence = committed.evidence.ok_or(ApiError(
        StatusCode::INTERNAL_SERVER_ERROR,
        "research evidence missing",
    ))?;
    Ok(Json(
        json!({"events": committed.events, "evidence": evidence}),
    ))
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
    research: Option<(ResearchDepth, String)>,
) -> Result<DurableTurn, ApiError> {
    commit(async move {
        let _permit = permit;
        let runtime = auth
            .runtime
            .as_ref()
            .ok_or(ApiError(
                StatusCode::SERVICE_UNAVAILABLE,
                "hosted chat runtime unavailable",
            ))?
            .clone();
        if !runtime.has_targets() {
            return Err(ApiError(
                StatusCode::PAYLOAD_TOO_LARGE,
                "hosted chat capacity is not configured",
            ));
        }
        let lease = runtime.acquire_workspace(id).await?;
        let snapshot = context::turn_snapshot(&catalog, &runtime, &owner, id, after_seq).await?;
        let (_, target) = runtime
            .target(Some(&snapshot.choice.harness))
            .map_err(|_| ApiError(StatusCode::CONFLICT, "requested hosted target is unavailable"))?;
        let target = target.clone();
        let model_budget = target
            .models
            .get(&snapshot.choice.model)
            .cloned()
            .ok_or(ApiError(
                StatusCode::CONFLICT,
                "requested model is unavailable for target",
            ))?;
        let plan = prepare_prompt(
            &runtime,
            &target,
            &model_budget,
            &snapshot,
            &user_text,
            progress.as_ref(),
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
        let evidence = research.map(|(depth, topic)| ResearchEvidenceRecord {
            id: identity.evidence_id.unwrap_or_else(Uuid::new_v4),
            chat_id: id,
            depth: depth.as_str().to_owned(),
            topic,
            summary: text.chars().take(1200).collect::<String>(),
            created_at_ms: crate::cloud_catalog::store::now_ms(),
        });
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
                    research_evidence: evidence.clone(),
                    summary: plan.summary,
                },
            )
            .await?;
        Ok(DurableTurn { events, evidence })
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
) -> Result<PromptPlan, ApiError> {
    let request_only = turn_payload::build(
        &snapshot.instructions,
        &snapshot.notes,
        None,
        &[],
        user_text,
    );
    if let Err(error) = budget::ensure_fits(model_budget, &request_only) {
        if error.0 == StatusCode::PAYLOAD_TOO_LARGE {
            return Err(ApiError(
                StatusCode::PAYLOAD_TOO_LARGE,
                "hosted chat input exceeds configured model capacity",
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
    let initial = build(summary.as_deref(), 0);
    if budget::fits(model_budget, &initial)? {
        return Ok(PromptPlan {
            prompt: initial,
            summary: None,
        });
    }
    if snapshot.exchanges.is_empty() {
        return Err(ApiError(
            StatusCode::PAYLOAD_TOO_LARGE,
            "hosted chat input exceeds configured model capacity",
        ));
    }
    if let Some(progress) = progress {
        progress("compacting", None);
    }
    let mut covered = 0;
    let mut batch = COMPACTION_BATCH;
    let prompt = loop {
        if covered >= snapshot.exchanges.len() {
            return Err(ApiError(
                StatusCode::PAYLOAD_TOO_LARGE,
                "hosted chat context exceeds configured model capacity",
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
        )
        .await
        {
            Ok(next) => {
                let mut selected_summary = next.clone();
                let mut selected_end = end;
                let mut candidate = build(Some(&selected_summary), selected_end);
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
                        )
                        .await?;
                        let refined_candidate = build(Some(&refined), refined_end);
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
                    "hosted context compaction made no progress",
                ));
            }
            Err(error) => return Err(error),
        }
    };
    if covered == 0 {
        return Err(ApiError(
            StatusCode::PAYLOAD_TOO_LARGE,
            "hosted context compaction made no progress",
        ));
    }
    budget::ensure_fits(model_budget, &prompt)?;
    let summary_text = summary.ok_or(ApiError(
        StatusCode::PAYLOAD_TOO_LARGE,
        "hosted context compaction made no progress",
    ))?;
    Ok(PromptPlan {
        prompt,
        summary: Some(SummaryCommit {
            covered_seq: snapshot.exchanges[covered - 1].end_seq,
            revision_hash: snapshot.revision.clone(),
            summary: summary_text,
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
    let response: std::pin::Pin<Box<dyn Future<Output = anyhow::Result<()>> + Send + '_>> =
        Box::pin(session.prompt(&prompt, collect));
    let result = response.await;
    session.shutdown().await;
    result.map_err(|_| runtime_error())?;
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
    ApiError(StatusCode::BAD_GATEWAY, "hosted chat turn failed")
}
