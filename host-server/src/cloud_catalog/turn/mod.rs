use acpc_protocol::orchestration::ResearchRequest;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Extension, Json, Path, State};
use axum::http::{HeaderMap, StatusCode};
use serde::Deserialize;
use uuid::Uuid;

use super::chat_turns::attempts::accept;
use super::chat_turns::preview::AttemptState;
use super::store::CloudCatalog;
use super::strings::{HOSTED_CHAT_ATTEMPT_NOT_FOUND, INVALID_CHAT_TURN};
use crate::ApiError;
use crate::extract::{json_body, path_value};
use crate::hosted_auth::{self, HostedAuth};
use crate::mutation::commit;
use crate::strings::RESEARCH_NEEDS_WEB_ACCESS;

mod activities;
mod execute;
mod prepare;
mod project_notes;
mod prompt_run;
mod stop;

pub(crate) use execute::{capture_effort_options, configured_runtime, run_turn};
pub(crate) use prompt_run::run_prompt;
pub(crate) use stop::{StopReason, TurnStop};

pub(crate) struct TurnRequest {
    pub auth: HostedAuth,
    pub catalog: CloudCatalog,
    pub owner: String,
    pub chat: Uuid,
    pub text: String,
    pub after_seq: i64,
    pub request_id: Uuid,
    pub turn_id: Uuid,
}

pub(crate) enum TurnEnd {
    Finished,
    Failed(String),
    Cancelled,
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
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<TurnInput>, JsonRejection>,
) -> Result<(StatusCode, Json<AttemptState>), ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let chat = path_value(id)?;
    let body = json_body(body)?;
    if body.text.trim().is_empty() || body.after_seq < 0 {
        return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_CHAT_TURN));
    }
    if body.research.is_some() {
        return Err(ApiError(StatusCode::CONFLICT, RESEARCH_NEEDS_WEB_ACCESS));
    }
    let attempt = commit(accept(TurnRequest {
        auth,
        catalog,
        owner,
        chat,
        text: body.text,
        after_seq: body.after_seq,
        request_id: body.request_id.unwrap_or_else(Uuid::new_v4),
        turn_id: Uuid::new_v4(),
    }))
    .await?;
    Ok((StatusCode::ACCEPTED, Json(attempt)))
}

pub(super) async fn cancel(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    ids: Result<Path<(Uuid, Uuid)>, PathRejection>,
) -> Result<StatusCode, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let (chat, attempt) = path_value(ids)?;
    if catalog.live_turns.stop_attempt(&owner, chat, attempt) {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError(
            StatusCode::NOT_FOUND,
            HOSTED_CHAT_ATTEMPT_NOT_FOUND,
        ))
    }
}
