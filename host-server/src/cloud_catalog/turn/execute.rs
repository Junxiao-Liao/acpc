use std::future::Future;
use std::sync::{Arc, Mutex};

use acpc_core::orchestration::AnswerCollector;
use acpc_protocol::events::Event;
use axum::http::StatusCode;
use rust_i18n::t;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::prepare::{PreparePromptRequest, prepare_prompt};
use super::{server_shutdown_error, turn_failed};
use crate::cloud_catalog::chat_turns::context;
use crate::cloud_catalog::store::{CloudCatalog, TurnCommitMeta};
use crate::cloud_catalog::strings::{
    HOSTED_CHAT_ANSWER_EMPTY, HOSTED_CHAT_CAPACITY_NOT_CONFIGURED, HOSTED_CHAT_RUNTIME_UNAVAILABLE,
    REQUESTED_HOSTED_TARGET_UNAVAILABLE, REQUESTED_MODEL_UNAVAILABLE_FOR_TARGET,
};
use crate::cloud_catalog::turn::{DurableTurn, TurnIdentity, TurnProgress};
use crate::cloud_catalog::turn_admission::{TurnAdmission, TurnPermit};
use crate::hosted_auth::HostedAuth;
use crate::hosted_runtime::{HostedRuntime, WorkspaceLease};
use crate::mutation::commit;
use crate::{ApiError, DetailedError};

const MAX_CAPTURED_ACTIVITY_UPDATES: usize = 64;

pub(crate) struct DurableTurnRequest {
    pub auth: HostedAuth,
    pub catalog: CloudCatalog,
    pub admission: TurnAdmission,
    pub owner: String,
    pub id: Uuid,
    pub user_text: String,
    pub after_seq: i64,
    pub identity: TurnIdentity,
    pub permit: TurnPermit,
    pub progress: Option<TurnProgress>,
    pub shutdown: CancellationToken,
}

pub(crate) async fn execute_durable_turn(
    request: DurableTurnRequest,
) -> Result<DurableTurn, DetailedError> {
    let DurableTurnRequest {
        auth,
        catalog,
        admission: _admission,
        owner,
        id,
        user_text,
        after_seq,
        identity,
        permit,
        progress,
        shutdown,
    } = request;
    Box::pin(commit(async move {
        let _permit = permit;
        if shutdown.is_cancelled() {
            return Err(server_shutdown_error().into());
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
            )
            .into());
        }
        let lease = runtime.acquire_workspace(id).await?;
        let snapshot = context::turn_snapshot(&catalog, &runtime, &owner, id, after_seq).await?;
        let (target, model_budget) = resolve_target(&runtime, &snapshot)?;
        let plan = Box::pin(prepare_prompt(PreparePromptRequest {
            runtime: &runtime,
            target: &target,
            model_budget: &model_budget,
            snapshot: &snapshot,
            user_text: &user_text,
            progress: progress.as_ref(),
            shutdown: &shutdown,
        }))
        .await?;
        if let Some(progress) = &progress {
            progress("starting", None);
        }
        let (text, activities, native_id) = run_prompt(PromptRun {
            runtime,
            target: &target,
            model: &snapshot.choice.model,
            prompt: plan.prompt,
            lease: lease.as_ref(),
            progress: progress.clone(),
            shutdown: shutdown.clone(),
            controls: TurnControls {
                effort: snapshot.choice.effort.as_deref(),
                discovery: Some((&catalog, &snapshot.choice.harness)),
            },
        })
        .await?;
        if text.trim().is_empty() {
            return Err(turn_failed(t!(HOSTED_CHAT_ANSWER_EMPTY)));
        }
        if let Some(progress) = &progress {
            progress("saving", Some(&text));
        }
        let turn_id = identity.turn_id;
        let events = build_turn_events(user_text, turn_id, &text, activities);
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
    }))
    .await
}

fn resolve_target(
    runtime: &HostedRuntime,
    snapshot: &context::TurnSnapshot,
) -> Result<
    (
        crate::hosted_runtime::Target,
        crate::hosted_runtime::ModelBudget,
    ),
    ApiError,
> {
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
    Ok((target, model_budget))
}

fn build_turn_events(
    user_text: String,
    turn_id: Uuid,
    text: &str,
    activities: Vec<Value>,
) -> Vec<Event> {
    let mut events = Vec::with_capacity(3 + activities.len());
    events.push(Event::PromptSubmitted {
        text: user_text,
        turn_id: Some(turn_id),
        source_turn_id: None,
        steered: false,
        research: None,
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
    events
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
    let Ok(encoded) = serde_json::to_string(
        &options
            .iter()
            .map(|choice| json!({"value": choice.value, "name": choice.name}))
            .collect::<Vec<_>>(),
    ) else {
        return;
    };
    let _ = catalog
        .save_effort_options(harness, &model, &encoded, current.as_deref())
        .await;
}

struct TurnControls<'a> {
    effort: Option<&'a str>,
    discovery: Option<(&'a CloudCatalog, &'a str)>,
}
struct PromptRun<'a> {
    runtime: HostedRuntime,
    target: &'a crate::hosted_runtime::Target,
    model: &'a str,
    prompt: String,
    lease: Option<&'a WorkspaceLease>,
    progress: Option<TurnProgress>,
    shutdown: CancellationToken,
    controls: TurnControls<'a>,
}

async fn run_prompt(run: PromptRun<'_>) -> Result<(String, Vec<Value>, String), DetailedError> {
    let PromptRun {
        runtime,
        target,
        model,
        prompt,
        lease,
        progress,
        shutdown,
        controls,
    } = run;
    let mut session = runtime
        .start_target(target, model, lease, false)
        .await
        .map_err(|error| turn_failed(format!("{error:#}")))?;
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
            collector.with_text(|text| {
                let preview = crate::cloud_catalog::store_helpers::truncate_utf8_preview(text);
                progress("generating", Some(&preview));
            });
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
        return Err(server_shutdown_error().into());
    }
    let outcome = result.map_err(|error| turn_failed(format!("{error:#}")))?;
    if outcome != acpc_core::turn_queue::TurnOutcome::Finished {
        return Err(turn_failed(""));
    }
    let answer = Arc::into_inner(answer)
        .ok_or_else(|| turn_failed(""))?
        .into_inner()
        .map_err(turn_failed)?;
    let captured = Arc::into_inner(activities)
        .ok_or_else(|| turn_failed(""))?
        .into_inner()
        .map_err(turn_failed)?;
    Ok((answer.into_text(), captured, native_id))
}
