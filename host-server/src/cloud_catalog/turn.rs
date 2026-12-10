use std::future::Future;
use std::sync::Arc;

use acpc_core::orchestration::AnswerCollector;
use acpc_protocol::capabilities::{ResearchDepth, format_research_command};
use acpc_protocol::events::{Event, SessionEvent};
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Extension, Json, Path, State};
use axum::http::{HeaderMap, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::store::CloudCatalog;
use super::turn_admission::TurnAdmission;
use super::turn_payload;
use crate::ApiError;
use crate::extract::{json_body, path_value};
use crate::hosted_auth::{self, HostedAuth};
use crate::hosted_runtime::{HostedRuntime, WorkspaceLease};
use crate::mutation::commit;

const MAX_CAPTURED_ACTIVITY_UPDATES: usize = 64;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TurnInput {
    text: String,
    after_seq: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ResearchInput {
    topic: String,
    depth: ResearchDepth,
    after_seq: i64,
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
    let committed = execute_durable_turn(
        auth,
        catalog,
        admission,
        owner,
        id,
        body.text,
        body.after_seq,
    )
    .await?;
    Ok(Json(committed))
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
    let committed = execute_durable_turn(
        auth,
        catalog.clone(),
        admission,
        owner.clone(),
        id,
        prompt_text,
        body.after_seq,
    )
    .await?;
    let summary = committed
        .iter()
        .rev()
        .find_map(|event| match &event.event {
            Event::AgentUpdate { update } => update
                .pointer("/content/text")
                .and_then(Value::as_str)
                .map(|text| text.chars().take(1200).collect::<String>()),
            _ => None,
        })
        .unwrap_or_default();
    let evidence = catalog
        .record_research_evidence(
            owner,
            id,
            body.depth.as_str().to_owned(),
            body.topic.trim().to_owned(),
            summary,
        )
        .await?;
    Ok(Json(json!({"events": committed, "evidence": evidence})))
}

async fn execute_durable_turn(
    auth: HostedAuth,
    catalog: CloudCatalog,
    admission: TurnAdmission,
    owner: String,
    id: Uuid,
    user_text: String,
    after_seq: i64,
) -> Result<Vec<SessionEvent>, ApiError> {
    commit(async move {
        catalog
            .clone()
            .turn_context(owner.clone(), id, after_seq)
            .await?;
        let runtime = auth
            .secret_chats
            .as_ref()
            .ok_or(ApiError(
                StatusCode::SERVICE_UNAVAILABLE,
                "hosted chat runtime unavailable",
            ))?
            .runtime();
        let _permit = admission.try_acquire(&owner, id)?;
        let lease = runtime.acquire_workspace(id).await?;
        let (instructions, notes, history) = catalog
            .clone()
            .turn_context(owner.clone(), id, after_seq)
            .await?;
        let prompt = turn_payload::build(&instructions, &notes, history, &user_text);
        let (text, activities) = run_prompt(runtime, prompt, lease.as_ref()).await?;
        if text.trim().is_empty() {
            return Err(runtime_error());
        }
        let turn_id = Uuid::new_v4();
        let mut events = Vec::with_capacity(3 + activities.len());
        events.push(Event::PromptSubmitted {
            text: user_text,
            turn_id: Some(turn_id),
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
        catalog.commit_turn(owner, id, after_seq, events).await
    })
    .await
}

async fn run_prompt(
    runtime: HostedRuntime,
    prompt: String,
    lease: Option<&WorkspaceLease>,
) -> Result<(String, Vec<Value>), ApiError> {
    let mut session = match lease {
        Some(lease) => runtime.start_workspace(lease).await,
        None => runtime.start().await,
    }
    .map_err(|_| runtime_error())?;
    let answer = Arc::new(std::sync::Mutex::new(AnswerCollector::default()));
    let activities = Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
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
        collector
            .lock()
            .map_err(|_| anyhow::anyhow!("answer collector unavailable"))?
            .push(&update)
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
    Ok((answer.into_text(), captured))
}

fn runtime_error() -> ApiError {
    ApiError(StatusCode::BAD_GATEWAY, "hosted chat turn failed")
}
