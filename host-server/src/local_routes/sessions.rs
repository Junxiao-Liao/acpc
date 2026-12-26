use acpc_core::orchestration::open_lead_connection;
use acpc_core::{Harness, LiveSession, NewSession, Registry, SavedLeadChoices};
use acpc_protocol::events::Event;
use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use rust_i18n::t;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::extract::{json_body, path_value};
use crate::local_routes::workspace::workspace_path;
use crate::mutation::commit;
use crate::strings::{
    INVALID_WORKSPACE, NO_HARNESS_CONFIGURED, REGISTRY_UNAVAILABLE, SESSION_ACTIVE_ELSEWHERE,
    SESSION_DELETION_FAILED, SESSION_LAUNCH_FAILED, SESSION_LAUNCH_FAILED_WITH_ERROR,
    SESSION_LIMIT_REACHED, SESSION_RECORDING_FAILED, SETTINGS_UNAVAILABLE, UNKNOWN_HARNESS,
    UNKNOWN_SESSION,
};
use crate::{ApiError, DetailedError, HostState};

pub(crate) const SESSION_LIMIT: usize = 16;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateSessionBody {
    #[serde(default)]
    harness: Option<String>,
    workspace: String,
}

pub(crate) async fn create_session(
    State(state): State<HostState>,
    body: Result<Json<CreateSessionBody>, JsonRejection>,
) -> Result<(StatusCode, Json<Value>), DetailedError> {
    let body = json_body(body)?;
    Box::pin(commit(Box::pin(create_session_inner(state, body)))).await
}

async fn create_session_inner(
    state: HostState,
    body: CreateSessionBody,
) -> Result<(StatusCode, Json<Value>), DetailedError> {
    let _operation = state.local_session_operation().await?;
    let workspace = workspace_path(&state.workspace_root, &body.workspace)
        .await
        .ok_or_else(|| DetailedError::message(StatusCode::BAD_REQUEST, INVALID_WORKSPACE))?;
    {
        let sessions = state.sessions.lock().await;
        if sessions.len() >= SESSION_LIMIT {
            return Err(DetailedError::message(
                StatusCode::CONFLICT,
                SESSION_LIMIT_REACHED,
            ));
        }
    }
    let settings = state.store.load_settings().await.map_err(|_| {
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, SETTINGS_UNAVAILABLE)
    })?;
    let target = resolve_create_target(&state, &body, &workspace, &settings).await?;
    let logical_session_id = Uuid::new_v4();
    let lease = state
        .store
        .try_claim(logical_session_id)
        .await
        .map_err(|_| {
            DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, SESSION_LAUNCH_FAILED)
        })?
        .ok_or_else(|| DetailedError::message(StatusCode::CONFLICT, SESSION_ACTIVE_ELSEWHERE))?;
    let mut session = open_target_session(&target, &settings).await?;
    let choices = SavedLeadChoices {
        store: &state.store,
        registry: &target.registry,
        harness: &target.harness,
        harness_id: &target.harness_id,
        model_id: None,
    };
    let requested_model = match choices.apply(&mut session).await {
        Ok(applied) => applied.requested_model,
        Err(error) => {
            session.shutdown().await;
            return Err(DetailedError::message(
                StatusCode::CONFLICT,
                t!(SESSION_LAUNCH_FAILED_WITH_ERROR, error = error).into_owned(),
            ));
        }
    };
    let binding = Event::HarnessBound {
        harness_id: target.harness_id.clone(),
        native_session_id: session.native_id.clone(),
        cwd: Some(target.wire_cwd.clone()),
        model_id: session.controls().current_model.clone().or(requested_model),
    };
    let recorded = async {
        state
            .store
            .create(logical_session_id, &target.wire_cwd)
            .await?;
        let events = std::iter::once(binding)
            .chain(session.looser_mode_event())
            .chain(session.take_notice_events())
            .collect();
        state.store.append_batch(logical_session_id, events).await?;
        Ok::<(), anyhow::Error>(())
    }
    .await;
    if recorded.is_err() {
        session.shutdown().await;
        return Err(DetailedError::message(
            StatusCode::INTERNAL_SERVER_ERROR,
            SESSION_RECORDING_FAILED,
        ));
    }
    let live = LiveSession::start(
        session,
        state.store.clone(),
        logical_session_id,
        lease,
        workspace,
    );
    let inserted = {
        let mut sessions = state.sessions.lock().await;
        if sessions.len() >= SESSION_LIMIT {
            false
        } else {
            sessions.insert(logical_session_id, live.clone());
            true
        }
    };
    if !inserted {
        live.stop().await;
        return Err(DetailedError::message(
            StatusCode::CONFLICT,
            SESSION_LIMIT_REACHED,
        ));
    }
    Ok((StatusCode::CREATED, Json(json!({"id":logical_session_id}))))
}

struct CreateTarget {
    workspace: std::path::PathBuf,
    harness_id: String,
    harness: Harness,
    wire_cwd: String,
    registry: Registry,
}

async fn resolve_create_target(
    state: &HostState,
    body: &CreateSessionBody,
    workspace: &std::path::Path,
    settings: &acpc_core::LocalSettings,
) -> Result<CreateTarget, DetailedError> {
    let registry = state.store.load_registry().await.map_err(|_| {
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, REGISTRY_UNAVAILABLE)
    })?;
    let harness_id = body
        .harness
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .or_else(|| settings.effective_lead(&registry))
        .ok_or_else(|| DetailedError::message(StatusCode::BAD_REQUEST, NO_HARNESS_CONFIGURED))?
        .to_owned();
    let harness = registry
        .harness(&harness_id)
        .map_err(|_| DetailedError::message(StatusCode::BAD_REQUEST, UNKNOWN_HARNESS))?
        .clone();
    let wire_cwd = harness
        .wire_cwd(workspace)
        .map_err(|_| DetailedError::message(StatusCode::BAD_REQUEST, INVALID_WORKSPACE))?
        .to_owned();
    Ok(CreateTarget {
        workspace: workspace.to_path_buf(),
        harness_id,
        harness,
        wire_cwd,
        registry,
    })
}

async fn open_target_session(
    target: &CreateTarget,
    settings: &acpc_core::LocalSettings,
) -> Result<acpc_core::Session, DetailedError> {
    let orchestration = settings.active_orchestration();
    let opened = async {
        let (connection, delegation) = open_lead_connection(
            &target.registry,
            &target.harness,
            &target.workspace,
            orchestration.as_ref(),
            true,
        )
        .await?;
        connection
            .new_session(NewSession {
                delegation,
                ..NewSession::in_directory(&target.wire_cwd)
            })
            .await
    };
    opened.await.map_err(|error: anyhow::Error| {
        DetailedError::message(
            StatusCode::INTERNAL_SERVER_ERROR,
            t!(SESSION_LAUNCH_FAILED_WITH_ERROR, error = error).into_owned(),
        )
    })
}

pub(crate) async fn release_session(
    State(state): State<HostState>,
    id: Result<Path<Uuid>, PathRejection>,
) -> Result<StatusCode, ApiError> {
    let id = path_value(id)?;
    commit(async move { release_session_inner(state, id).await }).await
}

async fn release_session_inner(state: HostState, id: Uuid) -> Result<StatusCode, ApiError> {
    let _operation = state.local_session_operation().await?;
    stop_live_session(&state, id)
        .await
        .then_some(StatusCode::NO_CONTENT)
        .ok_or(ApiError(StatusCode::NOT_FOUND, UNKNOWN_SESSION))
}

async fn stop_live_session(state: &HostState, id: Uuid) -> bool {
    let session = state.sessions.lock().await.remove(&id);
    match session {
        Some(session) => {
            session.stop().await;
            true
        }
        None => false,
    }
}

pub(crate) async fn delete_session(
    State(state): State<HostState>,
    id: Result<Path<Uuid>, PathRejection>,
) -> Result<StatusCode, ApiError> {
    let id = path_value(id)?;
    commit(async move { delete_session_inner(state, id).await }).await
}

async fn delete_session_inner(state: HostState, id: Uuid) -> Result<StatusCode, ApiError> {
    let _operation = state.local_session_operation().await?;
    stop_live_session(&state, id).await;
    if !state
        .store
        .exists(id)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, SESSION_DELETION_FAILED))?
    {
        return Err(ApiError(StatusCode::NOT_FOUND, UNKNOWN_SESSION));
    }
    let lease = state
        .store
        .try_claim(id)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, SESSION_DELETION_FAILED))?
        .ok_or(ApiError(StatusCode::CONFLICT, SESSION_ACTIVE_ELSEWHERE))?;
    let deleted = state
        .store
        .delete_session(id)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, SESSION_DELETION_FAILED))?;
    drop(lease);
    if !deleted {
        return Err(ApiError(StatusCode::NOT_FOUND, UNKNOWN_SESSION));
    }
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn live_session(state: &HostState, id: Uuid) -> Result<LiveSession, ApiError> {
    state
        .sessions
        .lock()
        .await
        .get(&id)
        .cloned()
        .ok_or(ApiError(StatusCode::NOT_FOUND, UNKNOWN_SESSION))
}
