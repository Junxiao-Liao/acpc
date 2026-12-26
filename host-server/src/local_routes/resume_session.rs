use acpc_core::{LiveSession, SavedLeadChoices, SavedSession, reopen_saved_session};
use axum::Json;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use rust_i18n::t;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::extract::path_value;
use crate::local_routes::sessions::SESSION_LIMIT;
use crate::local_routes::workspace::stored_workspace_path;
use crate::mutation::commit;
use crate::strings::{
    INVALID_WORKSPACE, REGISTRY_UNAVAILABLE, SESSION_ACTIVE, SESSION_LOOKUP_FAILED,
    SESSION_NOT_RESUMABLE, SESSION_RESUME_FAILED, SESSION_RESUME_FAILED_WITH_ERROR,
    SETTINGS_UNAVAILABLE, UNKNOWN_SESSION,
};
use crate::{DetailedError, HostState};

pub(crate) async fn resume_session(
    State(state): State<HostState>,
    id: Result<Path<Uuid>, PathRejection>,
) -> Result<(StatusCode, Json<Value>), DetailedError> {
    let id = path_value(id)?;
    Box::pin(commit(Box::pin(resume_session_inner(state, id)))).await
}

async fn resume_session_inner(
    state: HostState,
    id: Uuid,
) -> Result<(StatusCode, Json<Value>), DetailedError> {
    let _operation = state.local_session_operation().await?;
    {
        let sessions = state.sessions.lock().await;
        if sessions.contains_key(&id) || sessions.len() >= SESSION_LIMIT {
            return Err(DetailedError::message(StatusCode::CONFLICT, SESSION_ACTIVE));
        }
    }
    if !state.store.exists(id).await.map_err(|_| {
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, SESSION_LOOKUP_FAILED)
    })? {
        return Err(DetailedError::message(
            StatusCode::NOT_FOUND,
            UNKNOWN_SESSION,
        ));
    }
    let lease = state
        .store
        .try_claim(id)
        .await
        .map_err(|_| {
            DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, SESSION_RESUME_FAILED)
        })?
        .ok_or_else(|| DetailedError::message(StatusCode::CONFLICT, SESSION_ACTIVE))?;
    let binding = state.store.latest_binding(id).await.map_err(|_| {
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, SESSION_LOOKUP_FAILED)
    })?;
    let registry = state.store.load_registry().await.map_err(|_| {
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, REGISTRY_UNAVAILABLE)
    })?;
    let settings = state.store.load_settings().await.map_err(|_| {
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, SETTINGS_UNAVAILABLE)
    })?;
    let orchestration = settings.active_orchestration();
    let harness = registry
        .harness(&binding.harness_id)
        .map_err(|_| DetailedError::message(StatusCode::CONFLICT, SESSION_NOT_RESUMABLE))?;
    let local_cwd = stored_workspace_path(&state.workspace_root, &binding.cwd)
        .await
        .ok_or_else(|| DetailedError::message(StatusCode::BAD_REQUEST, INVALID_WORKSPACE))?;
    let mut session = Box::pin(reopen_saved_session(SavedSession {
        store: &state.store,
        registry: &registry,
        logical_session_id: id,
        local_cwd: &local_cwd,
        forms: true,
        orchestration,
    }))
    .await
    .map_err(|error| resume_failed(&error))?;
    let choices = SavedLeadChoices {
        store: &state.store,
        registry: &registry,
        harness,
        harness_id: &binding.harness_id,
        model_id: None,
    };
    let prepared = async {
        choices.apply(&mut session).await?;
        session.record_notices(&state.store, id).await
    };
    if let Err(error) = prepared.await {
        session.shutdown().await;
        return Err(resume_failed(&error));
    }
    let live = LiveSession::start(session, state.store.clone(), id, lease, local_cwd);
    let inserted = {
        let mut sessions = state.sessions.lock().await;
        if sessions.contains_key(&id) || sessions.len() >= SESSION_LIMIT {
            false
        } else {
            sessions.insert(id, live.clone());
            true
        }
    };
    if !inserted {
        live.stop().await;
        return Err(DetailedError::message(StatusCode::CONFLICT, SESSION_ACTIVE));
    }
    Ok((StatusCode::CREATED, Json(json!({"id":id}))))
}

fn resume_failed(error: &anyhow::Error) -> DetailedError {
    DetailedError::message(
        StatusCode::CONFLICT,
        t!(
            SESSION_RESUME_FAILED_WITH_ERROR,
            error = format!("{error:#}")
        )
        .into_owned(),
    )
}
