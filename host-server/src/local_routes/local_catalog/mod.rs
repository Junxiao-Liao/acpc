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
    TIER_HARNESS_NOT_CONFIGURED, TIER_HAS_SEVERAL_CANDIDATES, TIER_NOT_ACTIVE,
    TIER_PREFERENCES_CHANGED, UNKNOWN_TIER, UNKNOWN_TIER_MODEL,
};
use crate::{DetailedError, HostState};

mod harnesses;
mod profiles;
mod settings;
mod tiers;

pub(crate) use harnesses::{
    delete_harness, harnesses, probe_harness_config, registry_catalog, sync_registry,
    upsert_harness,
};
pub(crate) use profiles::{delete_profile, list_profiles, save_profile};
pub(crate) use settings::{get_settings, save_settings};
pub(crate) use tiers::{set_tier_preferences_route, tier_targets};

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
