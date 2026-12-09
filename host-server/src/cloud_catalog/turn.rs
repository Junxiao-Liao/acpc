use std::future::Future;
use std::sync::Arc;

use acpc_core::orchestration::AnswerCollector;
use acpc_protocol::events::{Event, SessionEvent};
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Extension, Json, Path, State};
use axum::http::{HeaderMap, StatusCode};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use super::store::CloudCatalog;
use super::turn_admission::TurnAdmission;
use super::turn_payload;
use crate::ApiError;
use crate::extract::{json_body, path_value};
use crate::hosted_auth::{self, HostedAuth};
use crate::hosted_runtime::{HostedRuntime, WorkspaceLease};
use crate::mutation::commit;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TurnInput {
    text: String,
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
    commit(async move {
        catalog.clone().turn_context(owner.clone(), id, body.after_seq).await?;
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
        let (instructions, history) = catalog
            .clone()
            .turn_context(owner.clone(), id, body.after_seq)
            .await?;
        let prompt = turn_payload::build(&instructions, history, &body.text);
        let text = run_prompt(runtime, prompt, lease.as_ref()).await?;
        if text.trim().is_empty() {
            return Err(runtime_error());
        }
        let turn_id = Uuid::new_v4();
        let events = [
            Event::PromptSubmitted {
                text: body.text,
                turn_id: Some(turn_id),
            },
            Event::AgentUpdate {
                update: json!({"sessionUpdate":"agent_message_chunk","messageId":turn_id,"content":{"type":"text","text":text}}),
            },
            Event::PromptFinished {
                turn_id: Some(turn_id),
            },
        ];
        Ok(Json(
            catalog.commit_turn(owner, id, body.after_seq, events).await?,
        ))
    })
    .await
}

async fn run_prompt(
    runtime: HostedRuntime,
    prompt: String,
    lease: Option<&WorkspaceLease>,
) -> Result<String, ApiError> {
    let mut session = match lease {
        Some(lease) => runtime.start_workspace(lease).await,
        None => runtime.start().await,
    }
    .map_err(|_| runtime_error())?;
    let answer = Arc::new(std::sync::Mutex::new(AnswerCollector::default()));
    let collector = Arc::clone(&answer);
    let collect = async move |update| {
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
    Ok(answer.into_text())
}

fn runtime_error() -> ApiError {
    ApiError(StatusCode::BAD_GATEWAY, "hosted chat turn failed")
}
