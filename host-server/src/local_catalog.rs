use acpc_core::{
    FusionProfile, Harness, LocalSettings, RegistryCatalogSnapshot, cached_registry_catalog,
    probe_harness_auto, sync_official_registry,
};
use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::extract::{json_body, path_value};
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
            "local session catalog unavailable",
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
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, "harnesses unavailable")
    })?;
    let mut cached_models = state
        .store
        .list_all_harness_models()
        .await
        .unwrap_or_default();
    let items: Vec<Value> = harnesses
        .into_iter()
        .map(|(id, harness)| {
            let models = cached_models.remove(&id).unwrap_or_default();
            json!({
                "id": id,
                "command": harness.command,
                "args": harness.args,
                "env": harness.env,
                "login": harness.login,
                "consumer_subscription": harness.consumer_subscription,
                "default_model": harness.default_model,
                "models": models,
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
            "registry cache unavailable",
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
                format!("ACP registry sync failed: {error}"),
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
            "harness command must not be empty",
        ));
    }
    match probe_harness_auto(&request.harness, &state.workspace_root).await {
        Ok((resolved, result)) => {
            if let Some(id) = request
                .harness_id
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                && !result.models.is_empty()
            {
                let _ = state
                    .store
                    .replace_harness_models(id, result.models.clone())
                    .await;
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
                format!("invalid harness configuration: {error}"),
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
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, "harness deletion failed")
    })?;
    if !deleted {
        return Err(DetailedError::message(
            StatusCode::NOT_FOUND,
            "harness not found",
        ));
    }
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn get_settings(
    State(state): State<HostState>,
) -> Result<Json<LocalSettings>, DetailedError> {
    let settings = state.store.load_settings().await.map_err(|_| {
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, "settings unavailable")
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
                format!("invalid settings: {error}"),
            )
        })?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn list_profiles(
    State(state): State<HostState>,
) -> Result<Json<Vec<FusionProfile>>, DetailedError> {
    let profiles = state.store.list_profiles().await.map_err(|_| {
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, "profiles unavailable")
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
        DetailedError::message(StatusCode::BAD_REQUEST, format!("invalid profile: {error}"))
    })?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn delete_profile(
    State(state): State<HostState>,
    name: Result<Path<String>, PathRejection>,
) -> Result<StatusCode, DetailedError> {
    let name = path_value(name)?;
    let deleted = state.store.delete_profile(&name).await.map_err(|_| {
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, "profile deletion failed")
    })?;
    if !deleted {
        return Err(DetailedError::message(
            StatusCode::NOT_FOUND,
            "profile not found",
        ));
    }
    Ok(StatusCode::NO_CONTENT)
}
