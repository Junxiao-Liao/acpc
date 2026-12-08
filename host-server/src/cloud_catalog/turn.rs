use std::sync::Arc;

use acpc_core::orchestration::AnswerCollector;
use acpc_protocol::events::{Event, SessionEvent};
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Extension, Json, Path, State};
use axum::http::{HeaderMap, StatusCode};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::Semaphore;
use uuid::Uuid;

use super::store::CloudCatalog;
use super::turn_payload;
use crate::ApiError;
use crate::extract::{json_body, path_value};
use crate::hosted_auth::{self, HostedAuth};
use crate::mutation::commit;

#[derive(Clone)]
pub(super) struct TurnAdmission(Arc<Semaphore>);

impl Default for TurnAdmission {
    fn default() -> Self {
        Self(Arc::new(Semaphore::new(4)))
    }
}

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
        let (instructions, history) = catalog.turn_context(&owner, id, body.after_seq).await?;
        let runtime = auth
            .secret_chats
            .as_ref()
            .ok_or(ApiError(
                StatusCode::SERVICE_UNAVAILABLE,
                "hosted chat runtime unavailable",
            ))?
            .runtime();
        let _slot = admission.0.try_acquire().map_err(|_| {
            ApiError(StatusCode::TOO_MANY_REQUESTS, "hosted chat runtime busy")
        })?;
        let prompt = turn_payload::build(&instructions, history, &body.text);
        let mut session = runtime.start().await.map_err(|_| runtime_error())?;
        let mut answer = AnswerCollector::default();
        let result = session
            .prompt(&prompt, async |update| answer.push(&update))
            .await;
        session.shutdown().await;
        result.map_err(|_| runtime_error())?;
        let text = answer.into_text();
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
            catalog
                .commit_turn(&owner, id, body.after_seq, events)
                .await?,
        ))
    })
    .await
}

fn runtime_error() -> ApiError {
    ApiError(StatusCode::BAD_GATEWAY, "hosted chat turn failed")
}
