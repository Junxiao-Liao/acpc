use std::path::{Path as FilePath, PathBuf};

use acpc_core::{
    LiveSession, ReopenedSession, SavedLeadChoices, SavedSession, reopen_saved_session,
};
use axum::Json;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use rust_i18n::t;
use serde::Serialize;
use uuid::Uuid;

use crate::extract::path_value;
use crate::local_routes::sessions::SESSION_LIMIT;
use crate::local_routes::workspace::stored_workspace_path;
use crate::mutation::commit;
use crate::strings::{
    INVALID_WORKSPACE, REGISTRY_UNAVAILABLE, SESSION_ACTIVE, SESSION_LOOKUP_FAILED,
    SESSION_RESUME_FAILED, SESSION_RESUME_FAILED_WITH_ERROR, SETTINGS_UNAVAILABLE, UNKNOWN_SESSION,
};
use crate::{DetailedError, HostState};

#[derive(Serialize)]
pub(crate) struct OpenedSession {
    id: Uuid,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    unsent_messages: Vec<String>,
}

pub(crate) async fn resume_session(
    State(state): State<HostState>,
    id: Result<Path<Uuid>, PathRejection>,
) -> Result<(StatusCode, Json<OpenedSession>), DetailedError> {
    let id = path_value(id)?;
    Box::pin(commit(Box::pin(resume_session_inner(state, id)))).await
}

async fn resume_session_inner(
    state: HostState,
    id: Uuid,
) -> Result<(StatusCode, Json<OpenedSession>), DetailedError> {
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
    let local_cwd = folder_to_continue_in(&state.workspace_root, &binding.cwd)
        .await
        .ok_or_else(|| DetailedError::message(StatusCode::BAD_REQUEST, INVALID_WORKSPACE))?;
    let ReopenedSession {
        mut session,
        harness_id,
    } = Box::pin(reopen_saved_session(SavedSession {
        store: &state.store,
        registry: &registry,
        logical_session_id: id,
        local_cwd: &local_cwd,
        forms: true,
        orchestration,
    }))
    .await
    .map_err(|error| resume_failed(&error))?;
    let prepared = async {
        let choices = SavedLeadChoices {
            store: &state.store,
            registry: &registry,
            harness: registry.harness(&harness_id)?,
            harness_id: &harness_id,
            model_id: None,
        };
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
    let unsent_messages = state.store.take_waiting_prompts(id).await.map_err(|_| {
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, SESSION_LOOKUP_FAILED)
    })?;
    let opened = OpenedSession {
        id,
        unsent_messages,
    };
    Ok((StatusCode::CREATED, Json(opened)))
}

async fn folder_to_continue_in(workspace_root: &FilePath, saved: &str) -> Option<PathBuf> {
    match tokio::fs::try_exists(saved).await {
        Ok(false) => tokio::fs::canonicalize(workspace_root).await.ok(),
        _ => stored_workspace_path(workspace_root, saved).await,
    }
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
