use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use acpc_core::DEFAULT_MODEL_EFFORT_KEY;
use acpc_core::harness_login::HarnessLoginAttempt;
use acpc_core::skills::discover_skills_async;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{Json, Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::extract::{json_body, path_value, query_value};
use crate::local_routes::sessions::live_session;
use crate::strings::{
    EFFORT_PREFERENCE_SAVE_FAILED, ENCODING_FAILED, HARNESS_LOGIN_NOT_CONFIGURED,
    HARNESS_NOT_FOUND, INVALID_MODE_ID, INVALID_MODEL_ID, INVALID_THOUGHT_LEVEL,
    LOGIN_ATTEMPT_NOT_FOUND, LOGIN_LAUNCH_FAILED, MODE_UPDATE_REJECTED,
    MODEL_PREFERENCE_SAVE_FAILED, MODEL_UPDATE_REJECTED, PREFERENCES_UNAVAILABLE,
    REGISTRY_UNAVAILABLE, SETTINGS_UNAVAILABLE, THOUGHT_LEVEL_UPDATE_REJECTED,
    TIER_HARNESS_NOT_CONFIGURED, TIER_NOT_ACTIVE, UNKNOWN_TIER,
};
use crate::{ApiError, HostState};

const MAX_LOGIN_ATTEMPTS: usize = 16;

#[derive(Clone, Default)]
pub(crate) struct LoginAttempts {
    entries: Arc<Mutex<BTreeMap<Uuid, (String, HarnessLoginAttempt)>>>,
}

#[derive(Deserialize)]
pub(crate) struct ModelSearchQuery {
    pub(crate) q: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SetModelBody {
    pub(crate) model_id: String,
    pub(crate) tier: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SetEffortBody {
    pub(crate) thought_level: String,
    pub(crate) tier: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SetModeBody {
    pub(crate) mode_id: String,
}

pub(crate) async fn session_controls(
    State(state): State<HostState>,
    id: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<Value>, ApiError> {
    let id = path_value(id)?;
    let session = live_session(&state, id).await?;
    let controls = session.controls().await;
    let (choices, native) = controls.effective_mode_choices();
    let mut encoded = serde_json::to_value(&controls)
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, ENCODING_FAILED))?;
    if let Some(map) = encoded.as_object_mut() {
        map.insert(
            "mode_choices".to_owned(),
            serde_json::to_value(&choices)
                .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, ENCODING_FAILED))?,
        );
        map.insert("mode_choices_native".to_owned(), json!(native));
    }
    Ok(Json(encoded))
}

pub(crate) async fn search_session_models(
    State(state): State<HostState>,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<ModelSearchQuery>, QueryRejection>,
) -> Result<Json<Value>, ApiError> {
    let id = path_value(id)?;
    let q = query_value(query)?.q.unwrap_or_default();
    let session = live_session(&state, id).await?;
    let controls = session.controls().await;
    let result = controls.search_models(&q);
    Ok(Json(serde_json::to_value(result).map_err(|_| {
        ApiError(StatusCode::INTERNAL_SERVER_ERROR, ENCODING_FAILED)
    })?))
}

pub(crate) async fn set_session_model(
    State(state): State<HostState>,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<SetModelBody>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let id = path_value(id)?;
    let body = json_body(body)?;
    if body.model_id.trim().is_empty() {
        return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_MODEL_ID));
    }
    let session = live_session(&state, id).await?;
    if let Some(tier) = resolve_tier_target(&state, body.tier.as_deref()).await? {
        let harness_id = tier_harness(&state, tier).await?;
        let saved = state
            .store
            .set_tier_preferences(tier, &harness_id, Some(body.model_id.trim()), None, None)
            .await
            .map_err(|_| ApiError(StatusCode::CONFLICT, MODEL_PREFERENCE_SAVE_FAILED))?;
        return Ok(Json(json!({
            "tier": tier.as_str(),
            "harness_id": harness_id,
            "model_id": saved.model_id,
            "effort": saved.effort,
            "revision": saved.revision,
            "applied": "next-assignment",
        })));
    }
    session
        .set_model(body.model_id.clone())
        .await
        .map_err(|_| ApiError(StatusCode::CONFLICT, MODEL_UPDATE_REJECTED))?;
    Ok(Json(json!({"model_id": body.model_id})))
}

async fn resolve_tier_target(
    state: &HostState,
    tier: Option<&str>,
) -> Result<Option<acpc_protocol::orchestration::Tier>, ApiError> {
    let Some(raw) = tier else {
        return Ok(None);
    };
    let parsed = acpc_protocol::orchestration::Tier::parse(raw)
        .ok_or(ApiError(StatusCode::BAD_REQUEST, UNKNOWN_TIER))?;
    if parsed == acpc_protocol::orchestration::Tier::Lead {
        return Ok(None);
    }
    let settings = state
        .store
        .load_settings()
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, SETTINGS_UNAVAILABLE))?;
    let orchestration = settings.active_orchestration();
    let active = match parsed {
        acpc_protocol::orchestration::Tier::Lead => true,
        acpc_protocol::orchestration::Tier::Middle => orchestration
            .as_ref()
            .is_some_and(|orch| orch.middle.is_some()),
        acpc_protocol::orchestration::Tier::Worker => orchestration.is_some(),
    };
    if !active {
        return Err(ApiError(StatusCode::CONFLICT, TIER_NOT_ACTIVE));
    }
    Ok(Some(parsed))
}

async fn tier_harness(
    state: &HostState,
    tier: acpc_protocol::orchestration::Tier,
) -> Result<String, ApiError> {
    let settings = state
        .store
        .load_settings()
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, SETTINGS_UNAVAILABLE))?;
    let orchestration = settings.active_orchestration();
    let harness = match tier {
        acpc_protocol::orchestration::Tier::Lead => settings.lead_harness,
        acpc_protocol::orchestration::Tier::Middle => {
            orchestration.as_ref().and_then(|orch| orch.middle.clone())
        }
        acpc_protocol::orchestration::Tier::Worker => {
            orchestration.as_ref().map(|orch| orch.worker.clone())
        }
    };
    harness.ok_or(ApiError(StatusCode::CONFLICT, TIER_HARNESS_NOT_CONFIGURED))
}

pub(crate) async fn set_session_effort(
    State(state): State<HostState>,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<SetEffortBody>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let id = path_value(id)?;
    let body = json_body(body)?;
    let thought_level = body.thought_level.trim().to_owned();
    if thought_level.is_empty() {
        return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_THOUGHT_LEVEL));
    }
    let session = live_session(&state, id).await?;
    if let Some(tier) = resolve_tier_target(&state, body.tier.as_deref()).await? {
        let harness_id = tier_harness(&state, tier).await?;
        let saved = state
            .store
            .get_tier_preferences(tier, &harness_id)
            .await
            .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, PREFERENCES_UNAVAILABLE))?;
        let model_id = saved
            .model_id
            .clone()
            .unwrap_or_else(|| DEFAULT_MODEL_EFFORT_KEY.to_owned());
        state
            .store
            .set_tier_model_effort(tier, &harness_id, &model_id, &thought_level)
            .await
            .map_err(|_| ApiError(StatusCode::CONFLICT, EFFORT_PREFERENCE_SAVE_FAILED))?;
        let saved = state
            .store
            .get_tier_preferences(tier, &harness_id)
            .await
            .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, PREFERENCES_UNAVAILABLE))?;
        return Ok(Json(json!({
            "tier": tier.as_str(),
            "harness_id": harness_id,
            "model_id": saved.model_id,
            "effort": saved.effort,
            "revision": saved.revision,
            "applied": "next-assignment",
        })));
    }
    session
        .set_thought_level(thought_level.clone())
        .await
        .map_err(|_| ApiError(StatusCode::CONFLICT, THOUGHT_LEVEL_UPDATE_REJECTED))?;
    Ok(Json(json!({"thought_level": thought_level})))
}

pub(crate) async fn set_session_mode(
    State(state): State<HostState>,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<SetModeBody>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let id = path_value(id)?;
    let body = json_body(body)?;
    let mode_id = body.mode_id.trim().to_owned();
    if mode_id.is_empty() {
        return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_MODE_ID));
    }
    let session = live_session(&state, id).await?;
    session
        .set_mode(mode_id.clone())
        .await
        .map_err(|_| ApiError(StatusCode::CONFLICT, MODE_UPDATE_REJECTED))?;
    let active_mode = session.active_mode().await.unwrap_or(mode_id);
    if let Ok(mut settings) = state.store.load_settings().await {
        settings.approval_mode = active_mode.clone();
        let _ = state.store.save_settings(&settings).await;
    }
    Ok(Json(json!({"mode_id": active_mode})))
}

pub(crate) async fn start_harness_login(
    State(state): State<HostState>,
    id: Result<Path<String>, PathRejection>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let harness_id = path_value(id)?;
    let registry = state
        .store
        .load_registry()
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, REGISTRY_UNAVAILABLE))?;
    let harness = registry
        .harness(&harness_id)
        .map_err(|_| ApiError(StatusCode::NOT_FOUND, HARNESS_NOT_FOUND))?;
    let Some(config) = harness.login() else {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            HARNESS_LOGIN_NOT_CONFIGURED,
        ));
    };
    let attempt = HarnessLoginAttempt::start(config, harness.env())
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, LOGIN_LAUNCH_FAILED))?;
    let status = attempt.status().await;
    let attempt_id = Uuid::new_v4();
    let mut entries = state.login_attempts.entries.lock().await;
    if entries.len() >= MAX_LOGIN_ATTEMPTS
        && let Some((oldest_id, (_, oldest))) = entries.pop_first()
    {
        let _ = oldest_id;
        oldest.cancel();
    }
    entries.insert(attempt_id, (harness_id, attempt));
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({"attempt_id": attempt_id, "status": status})),
    ))
}

pub(crate) async fn poll_harness_login(
    State(state): State<HostState>,
    ids: Result<Path<(String, Uuid)>, PathRejection>,
) -> Result<Json<Value>, ApiError> {
    let (harness_id, attempt_id) = path_value(ids)?;
    let attempt = {
        let entries = state.login_attempts.entries.lock().await;
        entries
            .get(&attempt_id)
            .filter(|(owner_harness, _)| owner_harness == &harness_id)
            .map(|(_, attempt)| attempt.clone())
    };
    let Some(attempt) = attempt else {
        return Err(ApiError(StatusCode::NOT_FOUND, LOGIN_ATTEMPT_NOT_FOUND));
    };
    let status = attempt.status().await;
    Ok(Json(json!({"attempt_id": attempt_id, "status": status})))
}

pub(crate) async fn cancel_harness_login(
    State(state): State<HostState>,
    ids: Result<Path<(String, Uuid)>, PathRejection>,
) -> Result<StatusCode, ApiError> {
    let (harness_id, attempt_id) = path_value(ids)?;
    let removed = {
        let mut entries = state.login_attempts.entries.lock().await;
        if entries
            .get(&attempt_id)
            .is_some_and(|(owner_harness, _)| owner_harness == &harness_id)
        {
            entries.remove(&attempt_id).map(|(_, attempt)| attempt)
        } else {
            None
        }
    };
    let Some(attempt) = removed else {
        return Err(ApiError(StatusCode::NOT_FOUND, LOGIN_ATTEMPT_NOT_FOUND));
    };
    attempt.cancel();
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn list_skills(State(state): State<HostState>) -> Result<Json<Value>, ApiError> {
    let root = state
        .skills_root
        .clone()
        .unwrap_or_else(|| PathBuf::from("skills"));
    let skills = discover_skills_async(root).await;
    let summary: Vec<Value> = skills
        .into_iter()
        .map(|skill| json!({"name": skill.name, "description": skill.description}))
        .collect();
    Ok(Json(json!(summary)))
}
