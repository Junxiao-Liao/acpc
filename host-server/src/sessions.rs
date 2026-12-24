use acpc_core::orchestration::{OrchestrationTier, open_delegated_connection};
use acpc_core::{
    LiveSession, NativeConnection, Peer, clear_placeholder_default_model, connect,
    record_session_model_effort_options, restore_remembered_thought_level,
};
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
use crate::mutation::commit;
use crate::strings::{
    INVALID_WORKSPACE, NO_HARNESS_CONFIGURED, REGISTRY_UNAVAILABLE, SESSION_ACTIVE_ELSEWHERE,
    SESSION_DELETION_FAILED, SESSION_LAUNCH_FAILED, SESSION_LAUNCH_FAILED_WITH_ERROR,
    SESSION_LIMIT_REACHED, SESSION_RECORDING_FAILED, SETTINGS_UNAVAILABLE, UNKNOWN_HARNESS,
    UNKNOWN_SESSION,
};
use crate::workspace::workspace_path;
use crate::{ApiError, DetailedError, HostState};

pub(crate) const SESSION_LIMIT: usize = 16;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateSessionBody {
    #[serde(default)]
    harness: Option<String>,
    workspace: String,
}

pub(crate) async fn create_session(
    State(state): State<HostState>,
    body: Result<Json<CreateSessionBody>, JsonRejection>,
) -> Result<(StatusCode, Json<Value>), DetailedError> {
    let body = json_body(body)?;
    commit(async move { create_session_inner(state, body).await }).await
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
    let harnesses = state.store.list_harnesses().await.map_err(|_| {
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, REGISTRY_UNAVAILABLE)
    })?;
    let settings = state.store.load_settings().await.map_err(|_| {
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, SETTINGS_UNAVAILABLE)
    })?;
    let harness_id = body
        .harness
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .or_else(|| {
            settings
                .lead_harness
                .as_deref()
                .filter(|id| harnesses.contains_key(*id))
                .or_else(|| harnesses.keys().next().map(String::as_str))
        })
        .ok_or_else(|| DetailedError::message(StatusCode::BAD_REQUEST, NO_HARNESS_CONFIGURED))?
        .to_owned();
    let harness = harnesses
        .get(&harness_id)
        .ok_or_else(|| DetailedError::message(StatusCode::BAD_REQUEST, UNKNOWN_HARNESS))?;
    let wire_cwd = harness
        .wire_cwd(&workspace)
        .map_err(|_| DetailedError::message(StatusCode::BAD_REQUEST, INVALID_WORKSPACE))?
        .to_owned();
    let logical_session_id = Uuid::new_v4();
    let lease = state
        .store
        .try_claim(logical_session_id)
        .await
        .map_err(|_| {
            DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, SESSION_LAUNCH_FAILED)
        })?
        .ok_or_else(|| DetailedError::message(StatusCode::CONFLICT, SESSION_ACTIVE_ELSEWHERE))?;
    let orchestration = settings.active_orchestration();
    let opened = match orchestration.as_ref() {
        Some(active) => {
            open_delegated_connection(harness, &workspace, active, OrchestrationTier::Lead, true)
                .await
                .map(|(connection, delegation)| (connection, Some(delegation)))
        }
        None => {
            let open = async {
                let transport = connect(harness, &workspace).await?;
                NativeConnection::open_with_forms(Peer::new(transport), true)
                    .await
                    .map(|connection| (connection, None))
            };
            open.await
        }
    };
    let (connection, delegation) = opened.map_err(|error| {
        DetailedError::message(
            StatusCode::INTERNAL_SERVER_ERROR,
            t!(SESSION_LAUNCH_FAILED_WITH_ERROR, error = error).into_owned(),
        )
    })?;
    let mut session = match delegation {
        Some(delegation) => {
            connection
                .new_session_with_delegation(&wire_cwd, delegation)
                .await
        }
        None => connection.new_session(&wire_cwd).await,
    }
    .map_err(|error| {
        DetailedError::message(
            StatusCode::INTERNAL_SERVER_ERROR,
            t!(SESSION_LAUNCH_FAILED_WITH_ERROR, error = error).into_owned(),
        )
    })?;
    if !session.controls().models.is_empty() {
        let _ = state
            .store
            .replace_harness_models(&harness_id, session.controls().models.clone())
            .await;
        clear_placeholder_default_model(
            &state.store,
            &harness_id,
            harness.default_model.as_deref(),
            &session.controls().models,
            session.controls().current_model.as_deref(),
        )
        .await;
    }
    record_session_model_effort_options(&session, &state.store, &harness_id).await;
    let legacy_tier_model = if settings.lead_harness.as_deref() == Some(harness_id.as_str()) {
        settings.lead_model.as_deref()
    } else {
        None
    };
    let tier_preference = state
        .store
        .get_tier_preferences(acpc_protocol::orchestration::Tier::Lead, &harness_id)
        .await
        .ok()
        .and_then(|values| values.model_id);
    let requested_model = harness
        .effective_model(tier_preference.as_deref().or(legacy_tier_model))
        .map(str::to_owned);
    if let Some(model_id) = requested_model.as_deref()
        && session.set_model(model_id).await.is_ok()
    {
        record_session_model_effort_options(&session, &state.store, &harness_id).await;
    }
    let tier_effort = match requested_model.as_deref() {
        Some(model_id) => state
            .store
            .get_tier_model_effort(
                acpc_protocol::orchestration::Tier::Lead,
                &harness_id,
                model_id,
            )
            .await
            .ok()
            .flatten(),
        None => None,
    };
    if let Some(level) = tier_effort {
        let _ = session.set_thought_level(&level).await;
    } else {
        restore_remembered_thought_level(
            &mut session,
            &state.store,
            &harness_id,
            requested_model.as_deref(),
        )
        .await;
    }
    let initial_mode = apply_initial_mode(&mut session, &settings.approval_mode).await;
    let binding = Event::HarnessBound {
        harness_id,
        native_session_id: session.native_id.clone(),
        cwd: Some(wire_cwd.clone()),
        model_id: session.controls().current_model.clone().or(requested_model),
    };
    let recorded = async {
        state.store.create(logical_session_id, &wire_cwd).await?;
        state.store.append(logical_session_id, binding).await?;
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
    if let Some(mode) = initial_mode {
        live.initialize_mode(mode).await;
    }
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

pub(crate) async fn delete_session(
    State(state): State<HostState>,
    id: Result<Path<Uuid>, PathRejection>,
) -> Result<StatusCode, ApiError> {
    let id = path_value(id)?;
    commit(async move { delete_session_inner(state, id).await }).await
}

async fn delete_session_inner(state: HostState, id: Uuid) -> Result<StatusCode, ApiError> {
    let _operation = state.local_session_operation().await?;
    let session = {
        let mut sessions = state.sessions.lock().await;
        sessions.remove(&id)
    };
    if let Some(session) = session {
        session.stop().await;
    }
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
        .ok_or(ApiError(
            StatusCode::CONFLICT,
            SESSION_ACTIVE_ELSEWHERE,
        ))?;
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

pub(crate) async fn apply_initial_mode(
    session: &mut acpc_core::Session,
    approval_mode: &str,
) -> Option<String> {
    if !approval_mode.trim().is_empty()
        && let Ok(resolved) = session.set_mode(approval_mode).await
    {
        return Some(resolved);
    }
    session
        .controls()
        .mode_option()
        .and_then(|option| option.current_value_str().map(str::to_owned))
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
