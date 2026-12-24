use acpc_core::{
    LiveSession, clear_placeholder_default_model, record_session_model_effort_options,
    restore_remembered_thought_level_for_tier, resume_logical_session,
};
use axum::Json;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use rust_i18n::t;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::extract::path_value;
use crate::mutation::commit;
use crate::local_routes::sessions::{SESSION_LIMIT, apply_initial_mode};
use crate::strings::{
    INVALID_WORKSPACE, REGISTRY_UNAVAILABLE, SESSION_ACTIVE, SESSION_LOOKUP_FAILED,
    SESSION_NOT_RESUMABLE, SESSION_RESUME_FAILED, SESSION_RESUME_FAILED_WITH_ERROR,
    SETTINGS_UNAVAILABLE, UNKNOWN_SESSION,
};
use crate::local_routes::workspace::stored_workspace_path;
use crate::{DetailedError, HostState};

pub(crate) async fn resume_session(
    State(state): State<HostState>,
    id: Result<Path<Uuid>, PathRejection>,
) -> Result<(StatusCode, Json<Value>), DetailedError> {
    let id = path_value(id)?;
    commit(async move { resume_session_inner(state, id).await }).await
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
    let mut session =
        resume_logical_session(harness, &local_cwd, &binding, true, orchestration.as_ref())
            .await
            .map_err(|_| DetailedError::message(StatusCode::CONFLICT, SESSION_NOT_RESUMABLE))?;
    let configured = configure_resumed_session(
        &mut session,
        &state,
        harness,
        &binding.harness_id,
        &settings,
    )
    .await;
    let (_, initial_mode) = match configured {
        Ok(pair) => pair,
        Err(error) => {
            session.shutdown().await;
            return Err(error);
        }
    };
    let live = LiveSession::start(session, state.store.clone(), id, lease, local_cwd);
    if let Some(mode) = initial_mode {
        live.initialize_mode(mode).await;
    }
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

async fn configure_resumed_session(
    session: &mut acpc_core::Session,
    state: &HostState,
    harness: &acpc_core::Harness,
    harness_id: &str,
    settings: &acpc_core::LocalSettings,
) -> Result<(Option<String>, Option<String>), DetailedError> {
    if !session.controls().models.is_empty() {
        let _ = state
            .store
            .replace_harness_models(harness_id, session.controls().models.clone())
            .await;
        clear_placeholder_default_model(
            &state.store,
            harness_id,
            harness.default_model.as_deref(),
            &session.controls().models,
            session.controls().current_model.as_deref(),
        )
        .await;
    }
    record_session_model_effort_options(session, &state.store, harness_id).await;
    let legacy_tier_model = if settings.lead_harness.as_deref() == Some(harness_id) {
        settings.lead_model.as_deref()
    } else {
        None
    };
    let tier_preference = state
        .store
        .get_tier_preferences(acpc_protocol::orchestration::Tier::Lead, harness_id)
        .await
        .ok()
        .and_then(|values| values.model_id);
    let requested_model = harness
        .effective_model(tier_preference.as_deref().or(legacy_tier_model))
        .map(str::to_owned);
    if let Some(model_id) = requested_model.as_deref()
        && session.set_model(model_id).await.is_ok()
    {
        record_session_model_effort_options(session, &state.store, harness_id).await;
    }
    restore_remembered_thought_level_for_tier(
        session,
        &state.store,
        harness_id,
        requested_model.as_deref(),
        Some(acpc_protocol::orchestration::Tier::Lead),
    )
    .await;
    match apply_initial_mode(session, &settings.approval_mode).await {
        Ok(mode) => Ok((requested_model, mode)),
        Err(error) => Err(DetailedError::message(
            StatusCode::CONFLICT,
            t!(SESSION_RESUME_FAILED_WITH_ERROR, error = error).into_owned(),
        )),
    }
}
