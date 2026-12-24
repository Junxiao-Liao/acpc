use acpc_core::{
    LiveSession, clear_placeholder_default_model, record_session_model_effort_options,
    restore_remembered_thought_level, resume_logical_session,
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
use crate::sessions::{SESSION_LIMIT, apply_initial_mode};
use crate::strings::{
    INVALID_WORKSPACE, REGISTRY_UNAVAILABLE, SESSION_ACTIVE, SESSION_LOOKUP_FAILED,
    SESSION_NOT_RESUMABLE, SESSION_RESUME_FAILED, SESSION_RESUME_FAILED_WITH_ERROR,
    SETTINGS_UNAVAILABLE, UNKNOWN_SESSION,
};
use crate::workspace::stored_workspace_path;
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
    if !session.controls().models.is_empty() {
        let _ = state
            .store
            .replace_harness_models(&binding.harness_id, session.controls().models.clone())
            .await;
        clear_placeholder_default_model(
            &state.store,
            &binding.harness_id,
            harness.default_model.as_deref(),
            &session.controls().models,
            session.controls().current_model.as_deref(),
        )
        .await;
    }
    record_session_model_effort_options(&session, &state.store, &binding.harness_id).await;
    let legacy_tier_model = if settings.lead_harness.as_deref() == Some(binding.harness_id.as_str())
    {
        settings.lead_model.as_deref()
    } else {
        None
    };
    let tier_preference = state
        .store
        .get_tier_preferences(
            acpc_protocol::orchestration::Tier::Lead,
            &binding.harness_id,
        )
        .await
        .ok()
        .and_then(|values| values.model_id);
    let requested_model = harness
        .effective_model(tier_preference.as_deref().or(legacy_tier_model))
        .map(str::to_owned);
    if let Some(model_id) = requested_model.as_deref()
        && session.set_model(model_id).await.is_ok()
    {
        record_session_model_effort_options(&session, &state.store, &binding.harness_id).await;
    }
    let tier_effort = match requested_model.as_deref() {
        Some(model_id) => state
            .store
            .get_tier_model_effort(
                acpc_protocol::orchestration::Tier::Lead,
                &binding.harness_id,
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
            &binding.harness_id,
            requested_model.as_deref(),
        )
        .await;
    }
    let initial_mode = match apply_initial_mode(&mut session, &settings.approval_mode).await {
        Ok(mode) => mode,
        Err(error) => {
            session.shutdown().await;
            return Err(DetailedError::message(
                StatusCode::CONFLICT,
                t!(SESSION_RESUME_FAILED_WITH_ERROR, error = error).into_owned(),
            ));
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
