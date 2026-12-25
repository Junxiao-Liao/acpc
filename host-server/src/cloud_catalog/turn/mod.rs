use std::fmt::Display;
use std::sync::Arc;

use acpc_protocol::events::SessionEvent;
use acpc_protocol::orchestration::ResearchRequest;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Extension, Json, Path, State};
use axum::http::{HeaderMap, StatusCode};
use serde::Deserialize;
use uuid::Uuid;

use super::store::CloudCatalog;
use super::strings::{
    HOSTED_CHAT_ATTEMPT_SERVER_SHUTDOWN, HOSTED_CHAT_TURN_FAILED, INVALID_CHAT_TURN,
};
use super::turn_admission::TurnAdmission;
use crate::extract::{json_body, path_value};
use crate::hosted_auth::{self, HostedAuth};
use crate::strings::RESEARCH_NEEDS_WEB_ACCESS;
use crate::{ApiError, DetailedError};

mod execute;
mod prepare;

pub(crate) use execute::{DurableTurnRequest, capture_effort_options, execute_durable_turn};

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
    #[serde(default)]
    research: Option<ResearchRequest>,
}

pub(super) async fn submit(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    Extension(admission): Extension<TurnAdmission>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<TurnInput>, JsonRejection>,
) -> Result<Json<Vec<SessionEvent>>, DetailedError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let body = json_body(body)?;
    if body.text.trim().is_empty() || body.after_seq < 0 {
        return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_CHAT_TURN).into());
    }
    if body.research.is_some() {
        return Err(ApiError(StatusCode::CONFLICT, RESEARCH_NEEDS_WEB_ACCESS).into());
    }
    let committed = Box::pin(super::chat_turns::attempts::submit_attempt(
        super::chat_turns::attempts::AttemptInput {
            auth,
            catalog,
            admission,
            owner,
            chat: id,
            text: body.text,
            after_seq: body.after_seq,
        },
        body.request_id,
    ))
    .await?;
    Ok(Json(committed.events))
}

fn turn_failed(reason: impl Display) -> DetailedError {
    DetailedError::because(StatusCode::BAD_GATEWAY, HOSTED_CHAT_TURN_FAILED, reason)
}

pub(super) fn server_shutdown_error() -> ApiError {
    ApiError(
        StatusCode::SERVICE_UNAVAILABLE,
        HOSTED_CHAT_ATTEMPT_SERVER_SHUTDOWN,
    )
}
