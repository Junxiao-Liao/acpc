use acpc_core::orchestration::{OrchestrationTier, open_delegated_connection};
use acpc_core::{
    Harness, LiveSession, NativeConnection, Peer, clear_placeholder_default_model, connect,
    record_session_model_effort_options, restore_remembered_thought_level_for_tier,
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
    let configured = configure_target_session(&mut session, &state, &target, &settings).await;
    let (requested_model, initial_mode) = match configured {
        Ok(pair) => pair,
        Err(error) => {
            session.shutdown().await;
            return Err(error);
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

struct CreateTarget {
    workspace: std::path::PathBuf,
    harness_id: String,
    harness: Harness,
    wire_cwd: String,
}

async fn resolve_create_target(
    state: &HostState,
    body: &CreateSessionBody,
    workspace: &std::path::Path,
    settings: &acpc_core::LocalSettings,
) -> Result<CreateTarget, DetailedError> {
    let harnesses = state.store.list_harnesses().await.map_err(|_| {
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, REGISTRY_UNAVAILABLE)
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
        .wire_cwd(workspace)
        .map_err(|_| DetailedError::message(StatusCode::BAD_REQUEST, INVALID_WORKSPACE))?
        .to_owned();
    Ok(CreateTarget {
        workspace: workspace.to_path_buf(),
        harness_id,
        harness: harness.clone(),
        wire_cwd,
    })
}

async fn open_target_session(
    target: &CreateTarget,
    settings: &acpc_core::LocalSettings,
) -> Result<acpc_core::Session, DetailedError> {
    let orchestration = settings.active_orchestration();
    let opened = match orchestration.as_ref() {
        Some(active) => open_delegated_connection(
            &target.harness,
            &target.workspace,
            active,
            OrchestrationTier::Lead,
            true,
        )
        .await
        .map(|(connection, delegation)| (connection, Some(delegation))),
        None => {
            let open = async {
                let transport = connect(&target.harness, &target.workspace).await?;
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
    match delegation {
        Some(delegation) => {
            connection
                .new_session_with_delegation(&target.wire_cwd, delegation)
                .await
        }
        None => connection.new_session(&target.wire_cwd).await,
    }
    .map_err(|error| {
        DetailedError::message(
            StatusCode::INTERNAL_SERVER_ERROR,
            t!(SESSION_LAUNCH_FAILED_WITH_ERROR, error = error).into_owned(),
        )
    })
}

async fn configure_target_session(
    session: &mut acpc_core::Session,
    state: &HostState,
    target: &CreateTarget,
    settings: &acpc_core::LocalSettings,
) -> Result<(Option<String>, Option<String>), DetailedError> {
    let harness_id = &target.harness_id;
    if !session.controls().models.is_empty() {
        let _ = state
            .store
            .replace_harness_models(harness_id, session.controls().models.clone())
            .await;
        clear_placeholder_default_model(
            &state.store,
            harness_id,
            target.harness.default_model.as_deref(),
            &session.controls().models,
            session.controls().current_model.as_deref(),
        )
        .await;
    }
    record_session_model_effort_options(session, &state.store, harness_id).await;
    let legacy_tier_model = if settings.lead_harness.as_deref() == Some(harness_id.as_str()) {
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
    let requested_model = target
        .harness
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
            t!(SESSION_LAUNCH_FAILED_WITH_ERROR, error = error).into_owned(),
        )),
    }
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

pub(crate) async fn apply_initial_mode(
    session: &mut acpc_core::Session,
    approval_mode: &str,
) -> anyhow::Result<Option<String>> {
    if !approval_mode.trim().is_empty() {
        return session
            .set_mode_or_manual_fallback(approval_mode)
            .await
            .map(Some);
    }
    Ok(session
        .controls()
        .mode_option()
        .and_then(|option| option.current_value_str().map(str::to_owned)))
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
