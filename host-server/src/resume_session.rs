use std::path::Path as StdPath;

use acpc_core::registry::Harness;
use acpc_core::{LiveSession, resume_logical_session};
use axum::Json;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::extract::path_value;
use crate::mutation::commit;
use crate::sessions::SESSION_LIMIT;
use crate::workspace::workspace_path;
use crate::{ApiError, HostState};

pub(crate) async fn resume_session(
    State(state): State<HostState>,
    id: Result<Path<Uuid>, PathRejection>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let id = path_value(id)?;
    commit(async move { resume_session_inner(state, id).await }).await
}

async fn resume_session_inner(
    state: HostState,
    id: Uuid,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let mut sessions = state.sessions.lock().await;
    if sessions.contains_key(&id) || sessions.len() >= SESSION_LIMIT {
        return Err(ApiError(StatusCode::CONFLICT, "session is active"));
    }
    if !state
        .store
        .exists(id)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "session lookup failed"))?
    {
        return Err(ApiError(StatusCode::NOT_FOUND, "unknown session"));
    }
    let lease = state
        .store
        .try_claim(id)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "session resume failed"))?
        .ok_or(ApiError(StatusCode::CONFLICT, "session is active"))?;
    let binding = state
        .store
        .latest_binding(id)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "session lookup failed"))?;
    let registry = state
        .registry
        .refresh()
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "registry unavailable"))?;
    let harness = registry
        .harness(&binding.harness_id)
        .map_err(|_| ApiError(StatusCode::CONFLICT, "session is not resumable"))?;
    if !matches!(harness, Harness::Stdio { .. }) {
        return Err(ApiError(StatusCode::CONFLICT, "session is not resumable"));
    }
    let root = tokio::fs::canonicalize(&state.workspace_root)
        .await
        .map_err(|_| ApiError(StatusCode::BAD_REQUEST, "invalid workspace"))?;
    let stored = tokio::fs::canonicalize(StdPath::new(&binding.cwd))
        .await
        .map_err(|_| ApiError(StatusCode::BAD_REQUEST, "invalid workspace"))?;
    let relative = stored
        .strip_prefix(&root)
        .map_err(|_| ApiError(StatusCode::BAD_REQUEST, "invalid workspace"))?;
    let relative_text = if relative.as_os_str().is_empty() {
        "."
    } else {
        relative
            .to_str()
            .ok_or(ApiError(StatusCode::BAD_REQUEST, "invalid workspace"))?
    };
    let local_cwd = workspace_path(&root, relative_text)
        .await
        .ok_or(ApiError(StatusCode::BAD_REQUEST, "invalid workspace"))?;
    let session = resume_logical_session(harness, &local_cwd, &binding, true)
        .await
        .map_err(|_| ApiError(StatusCode::CONFLICT, "session is not resumable"))?;
    let live = LiveSession::start(session, state.store.clone(), id, lease);
    sessions.insert(id, live);
    Ok((StatusCode::CREATED, Json(json!({"id":id}))))
}
