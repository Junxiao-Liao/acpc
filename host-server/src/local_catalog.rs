use acpc_core::{
    DEFAULT_MODEL_EFFORT_KEY, FusionProfile, Harness, LocalSettings, RegistryCatalogSnapshot,
    cached_registry_catalog, probe_harness_auto, record_model_effort_options,
    sync_official_registry,
};
use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use rust_i18n::t;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::extract::{json_body, path_value};
use crate::strings::{
    EFFORT_PREFERENCE_SAVE_FAILED, EMPTY_TIER_CHANGE, HARNESS_COMMAND_EMPTY,
    HARNESS_DELETION_FAILED, HARNESS_NOT_FOUND, HARNESSES_UNAVAILABLE,
    INVALID_HARNESS_CONFIGURATION, INVALID_PROFILE, INVALID_SETTINGS,
    LOCAL_SESSION_CATALOG_UNAVAILABLE, PREFERENCE_SAVE_FAILED, PREFERENCES_UNAVAILABLE,
    PROFILE_DELETION_FAILED, PROFILE_NOT_FOUND, PROFILES_UNAVAILABLE, REGISTRY_CACHE_UNAVAILABLE,
    REGISTRY_SYNC_FAILED, REGISTRY_UNAVAILABLE, SETTINGS_UNAVAILABLE, TIER_HARNESS_MISMATCH,
    TIER_HARNESS_NOT_CONFIGURED, TIER_NOT_ACTIVE, TIER_PREFERENCES_CHANGED, UNKNOWN_TIER,
    UNKNOWN_TIER_MODEL,
};
use crate::{DetailedError, HostState};

#[derive(Deserialize)]
pub(crate) struct ProbeHarnessRequest {
    #[serde(default)]
    harness_id: Option<String>,
    #[serde(flatten)]
    harness: Harness,
}

pub(crate) async fn local_sessions(
    State(state): State<HostState>,
) -> Result<Json<Value>, DetailedError> {
    let sessions = state.store.recent_sessions().await.map_err(|_| {
        DetailedError::message(
            StatusCode::INTERNAL_SERVER_ERROR,
            LOCAL_SESSION_CATALOG_UNAVAILABLE,
        )
    })?;
    let active_ids: Vec<_> = state.sessions.lock().await.keys().copied().collect();
    let items: Vec<Value> = sessions
        .into_iter()
        .map(|item| {
            json!({
                "id": item.id,
                "cwd": item.cwd,
                "created_at_ms": item.created_at_ms,
                "active": active_ids.contains(&item.id),
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

pub(crate) async fn harnesses(
    State(state): State<HostState>,
) -> Result<Json<Value>, DetailedError> {
    let harnesses = state.store.list_harnesses().await.map_err(|_| {
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, HARNESSES_UNAVAILABLE)
    })?;
    let mut cached_models = state
        .store
        .list_all_harness_models()
        .await
        .unwrap_or_default();
    let mut cached_effort_options = state
        .store
        .list_all_harness_effort_options()
        .await
        .unwrap_or_default();
    let mut cached_model_effort_options = state
        .store
        .list_all_harness_model_effort_options()
        .await
        .unwrap_or_default();
    let items: Vec<Value> = harnesses
        .into_iter()
        .map(|(id, harness)| {
            let models = cached_models.remove(&id).unwrap_or_default();
            let effort_options = cached_effort_options.remove(&id).unwrap_or_default();
            let model_effort_options = cached_model_effort_options.remove(&id).unwrap_or_default();
            json!({
                "id": id,
                "command": harness.command,
                "args": harness.args,
                "env": harness.env,
                "login": harness.login,
                "consumer_subscription": harness.consumer_subscription,
                "default_model": harness.default_model,
                "models": models,
                "effort_options": effort_options,
                "model_effort_options": model_effort_options,
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

pub(crate) async fn registry_catalog(
    State(state): State<HostState>,
) -> Result<Json<RegistryCatalogSnapshot>, DetailedError> {
    let snapshot = cached_registry_catalog(&state.store).await.map_err(|_| {
        DetailedError::message(
            StatusCode::INTERNAL_SERVER_ERROR,
            REGISTRY_CACHE_UNAVAILABLE,
        )
    })?;
    Ok(Json(snapshot))
}

pub(crate) async fn sync_registry(
    State(state): State<HostState>,
) -> Result<Json<RegistryCatalogSnapshot>, DetailedError> {
    let snapshot = sync_official_registry(&state.store)
        .await
        .map_err(|error| {
            DetailedError::message(
                StatusCode::BAD_GATEWAY,
                t!(REGISTRY_SYNC_FAILED, error = error).into_owned(),
            )
        })?;
    Ok(Json(snapshot))
}

pub(crate) async fn probe_harness_config(
    State(state): State<HostState>,
    body: Result<Json<ProbeHarnessRequest>, JsonRejection>,
) -> Result<Json<Value>, DetailedError> {
    let request = json_body(body)?;
    if request.harness.command.trim().is_empty() {
        return Err(DetailedError::message(
            StatusCode::BAD_REQUEST,
            HARNESS_COMMAND_EMPTY,
        ));
    }
    match probe_harness_auto(&request.harness, &state.workspace_root).await {
        Ok((resolved, result)) => {
            if let Some(id) = request
                .harness_id
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                if !result.models.is_empty() {
                    let _ = state
                        .store
                        .replace_harness_models(id, result.models.clone())
                        .await;
                }
                if let Some(model_id) = result.current_model.as_deref() {
                    record_model_effort_options(
                        &state.store,
                        id,
                        model_id,
                        result.effort_options.clone(),
                    )
                    .await;
                } else if !result.effort_options.is_empty() {
                    let _ = state
                        .store
                        .replace_harness_effort_options(id, result.effort_options.clone())
                        .await;
                }
            }
            Ok(Json(json!({
                "ok": true,
                "protocol_version": result.protocol_label(),
                "agent_name": result.agent_name,
                "agent_version": result.agent_version,
                "summary": result.summary(),
                "capabilities": result.capabilities,
                "models": result.models,
                "current_model": result.current_model,
                "effort_options": result.effort_options,
                "current_effort": result.current_effort,
                "session_note": result.session_note,
                "resolved_command": resolved.command,
                "resolved_args": resolved.args,
            })))
        }
        Err(error) => Ok(Json(json!({
            "ok": false,
            "error": error.to_string(),
        }))),
    }
}

pub(crate) async fn upsert_harness(
    State(state): State<HostState>,
    id: Result<Path<String>, PathRejection>,
    body: Result<Json<Harness>, JsonRejection>,
) -> Result<StatusCode, DetailedError> {
    let id = path_value(id)?;
    let harness = json_body(body)?;
    state
        .store
        .upsert_harness(&id, &harness)
        .await
        .map_err(|error| {
            DetailedError::message(
                StatusCode::BAD_REQUEST,
                t!(INVALID_HARNESS_CONFIGURATION, error = error).into_owned(),
            )
        })?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn delete_harness(
    State(state): State<HostState>,
    id: Result<Path<String>, PathRejection>,
) -> Result<StatusCode, DetailedError> {
    let id = path_value(id)?;
    let deleted = state.store.delete_harness(&id).await.map_err(|_| {
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, HARNESS_DELETION_FAILED)
    })?;
    if !deleted {
        return Err(DetailedError::message(
            StatusCode::NOT_FOUND,
            HARNESS_NOT_FOUND,
        ));
    }
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn get_settings(
    State(state): State<HostState>,
) -> Result<Json<LocalSettings>, DetailedError> {
    let settings = state.store.load_settings().await.map_err(|_| {
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, SETTINGS_UNAVAILABLE)
    })?;
    Ok(Json(settings))
}

pub(crate) async fn save_settings(
    State(state): State<HostState>,
    body: Result<Json<LocalSettings>, JsonRejection>,
) -> Result<StatusCode, DetailedError> {
    let settings = json_body(body)?;
    state
        .store
        .save_settings(&settings)
        .await
        .map_err(|error| {
            DetailedError::message(
                StatusCode::BAD_REQUEST,
                t!(INVALID_SETTINGS, error = error).into_owned(),
            )
        })?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn list_profiles(
    State(state): State<HostState>,
) -> Result<Json<Vec<FusionProfile>>, DetailedError> {
    let profiles = state.store.list_profiles().await.map_err(|_| {
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, PROFILES_UNAVAILABLE)
    })?;
    Ok(Json(profiles))
}

pub(crate) async fn save_profile(
    State(state): State<HostState>,
    name: Result<Path<String>, PathRejection>,
    body: Result<Json<FusionProfile>, JsonRejection>,
) -> Result<StatusCode, DetailedError> {
    let name = path_value(name)?;
    let mut profile = json_body(body)?;
    profile.name = name;
    state.store.save_profile(&profile).await.map_err(|error| {
        DetailedError::message(
            StatusCode::BAD_REQUEST,
            t!(INVALID_PROFILE, error = error).into_owned(),
        )
    })?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn delete_profile(
    State(state): State<HostState>,
    name: Result<Path<String>, PathRejection>,
) -> Result<StatusCode, DetailedError> {
    let name = path_value(name)?;
    let deleted = state.store.delete_profile(&name).await.map_err(|_| {
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, PROFILE_DELETION_FAILED)
    })?;
    if !deleted {
        return Err(DetailedError::message(
            StatusCode::NOT_FOUND,
            PROFILE_NOT_FOUND,
        ));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub(crate) struct SetTierPreferencesRequest {
    tier: String,
    harness_id: String,
    #[serde(default)]
    expected_revision: Option<i64>,
    #[serde(default)]
    model_id: Option<String>,
    #[serde(default)]
    thought_level: Option<String>,
}

fn tier_configured_harness(
    settings: &acpc_core::LocalSettings,
    harnesses: &std::collections::BTreeMap<String, Harness>,
    tier: acpc_protocol::orchestration::Tier,
) -> Option<String> {
    use acpc_protocol::orchestration::Tier;
    match tier {
        Tier::Lead => settings
            .lead_harness
            .as_deref()
            .filter(|id| harnesses.contains_key(*id))
            .or_else(|| harnesses.keys().next().map(String::as_str))
            .map(str::to_owned),
        Tier::Middle => settings.active_orchestration().and_then(|orch| orch.middle),
        Tier::Worker => settings.active_orchestration().map(|orch| orch.worker),
    }
}

fn tier_topology_active(
    settings: &acpc_core::LocalSettings,
    tier: acpc_protocol::orchestration::Tier,
) -> bool {
    use acpc_protocol::orchestration::Tier;
    let orchestration = settings.active_orchestration();
    match tier {
        Tier::Lead => true,
        Tier::Middle => orchestration
            .as_ref()
            .is_some_and(|orch| orch.middle.is_some()),
        Tier::Worker => orchestration.is_some(),
    }
}

pub(crate) async fn tier_targets(
    State(state): State<HostState>,
) -> Result<Json<Value>, DetailedError> {
    use acpc_protocol::orchestration::Tier;
    let harnesses = state.store.list_harnesses().await.map_err(|_| {
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, REGISTRY_UNAVAILABLE)
    })?;
    let settings = state.store.load_settings().await.map_err(|_| {
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, SETTINGS_UNAVAILABLE)
    })?;
    let mut targets = Vec::new();
    for tier in [Tier::Lead, Tier::Middle, Tier::Worker] {
        let active = tier_topology_active(&settings, tier);
        let harness_id = tier_configured_harness(&settings, &harnesses, tier);
        let mut target = json!({
            "tier": tier.as_str(),
            "active": active,
            "harness_id": harness_id,
        });
        if let Some(harness_id) = harness_id.as_deref() {
            let saved = state
                .store
                .get_tier_preferences(tier, harness_id)
                .await
                .unwrap_or(acpc_core::TierPreferenceValues {
                    model_id: None,
                    effort: None,
                    revision: 0,
                });
            let legacy = match tier {
                Tier::Lead => settings.lead_model.as_deref(),
                Tier::Middle => settings.middle_model.as_deref(),
                Tier::Worker => settings.worker_model.as_deref(),
            };
            let harness = harnesses.get(harness_id);
            let resolution = match harness {
                Some(harness) => Some(
                    acpc_core::tier_preferences::resolve_tier_model(
                        &state.store,
                        harness,
                        harness_id,
                        tier,
                        None,
                        legacy,
                    )
                    .await,
                ),
                None => None,
            };
            let choices = state
                .store
                .list_harness_models(harness_id)
                .await
                .unwrap_or_default();
            target["model_id"] = json!(saved.model_id);
            target["effort"] = json!(saved.effort);
            target["revision"] = json!(saved.revision);
            target["effective_model"] =
                json!(resolution.as_ref().and_then(|value| value.model_id.clone()));
            target["effective_effort"] =
                json!(resolution.as_ref().and_then(|value| value.effort.clone()));
            target["source"] = json!(
                resolution
                    .as_ref()
                    .map(|value| format!("{:?}", value.source))
            );
            target["model_choices"] = json!(choices);
        }
        targets.push(target);
    }
    Ok(Json(json!({ "targets": targets })))
}

pub(crate) async fn set_tier_preferences_route(
    State(state): State<HostState>,
    body: Result<Json<SetTierPreferencesRequest>, JsonRejection>,
) -> Result<Json<Value>, DetailedError> {
    use acpc_protocol::orchestration::Tier;
    let body = json_body(body)?;
    let tier = Tier::parse(body.tier.trim())
        .ok_or_else(|| DetailedError::message(StatusCode::BAD_REQUEST, UNKNOWN_TIER))?;
    let harnesses = state.store.list_harnesses().await.map_err(|_| {
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, REGISTRY_UNAVAILABLE)
    })?;
    let settings = state.store.load_settings().await.map_err(|_| {
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, SETTINGS_UNAVAILABLE)
    })?;
    if !tier_topology_active(&settings, tier) {
        return Err(DetailedError::message(
            StatusCode::CONFLICT,
            TIER_NOT_ACTIVE,
        ));
    }
    let configured = tier_configured_harness(&settings, &harnesses, tier)
        .ok_or_else(|| DetailedError::message(StatusCode::CONFLICT, TIER_HARNESS_NOT_CONFIGURED))?;
    if body.harness_id.trim() != configured {
        return Err(DetailedError::message(
            StatusCode::CONFLICT,
            TIER_HARNESS_MISMATCH,
        ));
    }
    let model = body
        .model_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let effort = body
        .thought_level
        .as_deref()
        .map(str::trim)
        .map(str::to_owned);
    if model.is_none() && effort.is_none() {
        return Err(DetailedError::message(
            StatusCode::BAD_REQUEST,
            EMPTY_TIER_CHANGE,
        ));
    }
    if let Some(model) = model.as_deref() {
        let cached = state
            .store
            .list_harness_models(&configured)
            .await
            .unwrap_or_default();
        if !cached.is_empty() && !cached.iter().any(|entry| entry.id == model) {
            return Err(DetailedError::message(
                StatusCode::BAD_REQUEST,
                UNKNOWN_TIER_MODEL,
            ));
        }
    }
    let saved_before = state
        .store
        .get_tier_preferences(tier, &configured)
        .await
        .map_err(|_| {
            DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, PREFERENCES_UNAVAILABLE)
        })?;
    match model {
        Some(model) => {
            state
                .store
                .set_tier_preferences(
                    tier,
                    &configured,
                    Some(&model),
                    effort.as_deref(),
                    body.expected_revision,
                )
                .await
                .map_err(|error| {
                    DetailedError::message(
                        StatusCode::CONFLICT,
                        t!(PREFERENCE_SAVE_FAILED, error = error).into_owned(),
                    )
                })?;
        }
        None => {
            let Some(effort) = effort else {
                return Err(DetailedError::message(
                    StatusCode::BAD_REQUEST,
                    EMPTY_TIER_CHANGE,
                ));
            };
            let target_model = saved_before
                .model_id
                .clone()
                .unwrap_or_else(|| DEFAULT_MODEL_EFFORT_KEY.to_owned());
            if body
                .expected_revision
                .is_some_and(|expected| expected != saved_before.revision)
            {
                return Err(DetailedError::message(
                    StatusCode::CONFLICT,
                    TIER_PREFERENCES_CHANGED,
                ));
            }
            if effort.is_empty() {
                state
                    .store
                    .set_tier_preferences(
                        tier,
                        &configured,
                        saved_before.model_id.as_deref(),
                        Some(effort.as_str()),
                        body.expected_revision,
                    )
                    .await
                    .map_err(|error| {
                        DetailedError::message(
                            StatusCode::CONFLICT,
                            t!(PREFERENCE_SAVE_FAILED, error = error).into_owned(),
                        )
                    })?;
            } else {
                state
                    .store
                    .set_tier_model_effort(tier, &configured, &target_model, &effort)
                    .await
                    .map_err(|_| {
                        DetailedError::message(StatusCode::CONFLICT, EFFORT_PREFERENCE_SAVE_FAILED)
                    })?;
            }
        }
    }
    let saved = state
        .store
        .get_tier_preferences(tier, &configured)
        .await
        .map_err(|_| {
            DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, PREFERENCES_UNAVAILABLE)
        })?;
    Ok(Json(json!({
        "tier": tier.as_str(),
        "harness_id": configured,
        "model_id": saved.model_id,
        "effort": saved.effort,
        "revision": saved.revision,
    })))
}
