use acpc_core::{
    FusionProfile, Harness, LocalSettings, RegistryCatalogSnapshot, cached_registry_catalog,
    commands_on_this_computer, probe_harness_auto, record_model_effort_options,
    sync_official_registry,
};
use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use rust_i18n::t;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::extract::{json_body, path_value};
use crate::strings::{
    HARNESS_COMMAND_EMPTY, HARNESS_DELETION_FAILED, HARNESS_NOT_FOUND, HARNESSES_UNAVAILABLE,
    INVALID_HARNESS_CONFIGURATION, INVALID_PROFILE, INVALID_SETTINGS,
    LOCAL_SESSION_CATALOG_UNAVAILABLE, PROFILE_DELETION_FAILED, PROFILE_NOT_FOUND,
    PROFILES_UNAVAILABLE, REGISTRY_CACHE_UNAVAILABLE, REGISTRY_SYNC_FAILED, SETTINGS_UNAVAILABLE,
};
use crate::{DetailedError, HostState};

mod harnesses;
mod profiles;
mod settings;
mod tiers;

pub(crate) use harnesses::{
    delete_harness, harnesses, probe_harness_config, registry_catalog, rename_harness,
    sync_registry, upsert_harness,
};
pub(crate) use profiles::{delete_profile, list_profiles, save_profile};
pub(crate) use settings::{get_settings, save_settings};
pub(crate) use tiers::{save_tier_setup, tier_setup};

fn with_changes<T: Serialize + DeserializeOwned>(
    stored: &T,
    changes: Map<String, Value>,
) -> anyhow::Result<T> {
    let mut fields = match serde_json::to_value(stored)? {
        Value::Object(fields) => fields,
        _ => Map::new(),
    };
    fields.extend(changes);
    Ok(serde_json::from_value(Value::Object(fields))?)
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
    let live = state.sessions.lock().await.clone();
    let mut items = Vec::with_capacity(sessions.len());
    for item in sessions {
        let session = live.get(&item.id);
        let working = match session {
            Some(session) => !session.is_idle().await,
            None => false,
        };
        items.push(json!({
            "id": item.id,
            "cwd": item.cwd,
            "created_at_ms": item.created_at_ms,
            "last_activity_ms": item.last_activity_ms,
            "title": item.title,
            "harness": item.harness,
            "active": session.is_some(),
            "working": working,
        }));
    }
    Ok(Json(json!(items)))
}
