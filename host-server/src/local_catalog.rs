use acpc_core::{
    FusionProfile, Harness, LocalSettings, RegistryCatalogSnapshot, cached_registry_catalog,
    probe_harness, sync_official_registry,
};
use acpc_protocol::local_sessions::LocalSessionSummary;
use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde_json::{Value, json};

use crate::extract::{json_body, path_value};
use crate::{ApiError, HostState};

pub(crate) async fn local_sessions(
    State(state): State<HostState>,
) -> Result<Json<Vec<LocalSessionSummary>>, ApiError> {
    let sessions = state.store.recent_sessions().await.map_err(|_| {
        ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            "local session catalog unavailable",
        )
    })?;
    Ok(Json(sessions))
}

pub(crate) async fn harnesses(State(state): State<HostState>) -> Result<Json<Value>, ApiError> {
    let harnesses = state
        .store
        .list_harnesses()
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "harnesses unavailable"))?;
    let items: Vec<Value> = harnesses
        .into_iter()
        .map(|(id, harness)| {
            json!({
                "id": id,
                "command": harness.command,
                "args": harness.args,
                "env": harness.env,
                "login": harness.login,
                "consumer_subscription": harness.consumer_subscription,
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

pub(crate) async fn registry_catalog(
    State(state): State<HostState>,
) -> Result<Json<RegistryCatalogSnapshot>, ApiError> {
    let snapshot = cached_registry_catalog(&state.store).await.map_err(|_| {
        ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            "registry cache unavailable",
        )
    })?;
    Ok(Json(snapshot))
}

pub(crate) async fn sync_registry(
    State(state): State<HostState>,
) -> Result<Json<RegistryCatalogSnapshot>, ApiError> {
    let snapshot = sync_official_registry(&state.store)
        .await
        .map_err(|_| ApiError(StatusCode::BAD_GATEWAY, "ACP registry sync failed"))?;
    Ok(Json(snapshot))
}

pub(crate) async fn probe_harness_config(
    State(state): State<HostState>,
    body: Result<Json<Harness>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let harness = json_body(body)?;
    if harness.command.trim().is_empty() {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "harness command must not be empty",
        ));
    }
    match probe_harness(&harness, &state.workspace_root).await {
        Ok(result) => Ok(Json(json!({
            "ok": true,
            "protocol_version": result.protocol_label(),
            "agent_name": result.agent_name,
            "agent_version": result.agent_version,
            "summary": result.summary(),
            "capabilities": result.capabilities,
        }))),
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
) -> Result<StatusCode, ApiError> {
    let id = path_value(id)?;
    let harness = json_body(body)?;
    state
        .store
        .upsert_harness(&id, &harness)
        .await
        .map_err(|_| ApiError(StatusCode::BAD_REQUEST, "invalid harness configuration"))?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn delete_harness(
    State(state): State<HostState>,
    id: Result<Path<String>, PathRejection>,
) -> Result<StatusCode, ApiError> {
    let id = path_value(id)?;
    let deleted = state
        .store
        .delete_harness(&id)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "harness deletion failed"))?;
    if !deleted {
        return Err(ApiError(StatusCode::NOT_FOUND, "harness not found"));
    }
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn get_settings(
    State(state): State<HostState>,
) -> Result<Json<LocalSettings>, ApiError> {
    let settings = state
        .store
        .load_settings()
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "settings unavailable"))?;
    Ok(Json(settings))
}

pub(crate) async fn save_settings(
    State(state): State<HostState>,
    body: Result<Json<LocalSettings>, JsonRejection>,
) -> Result<StatusCode, ApiError> {
    let settings = json_body(body)?;
    state
        .store
        .save_settings(&settings)
        .await
        .map_err(|_| ApiError(StatusCode::BAD_REQUEST, "invalid settings"))?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn list_profiles(
    State(state): State<HostState>,
) -> Result<Json<Vec<FusionProfile>>, ApiError> {
    let profiles = state
        .store
        .list_profiles()
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "profiles unavailable"))?;
    Ok(Json(profiles))
}

pub(crate) async fn save_profile(
    State(state): State<HostState>,
    name: Result<Path<String>, PathRejection>,
    body: Result<Json<FusionProfile>, JsonRejection>,
) -> Result<StatusCode, ApiError> {
    let name = path_value(name)?;
    let mut profile = json_body(body)?;
    profile.name = name;
    state
        .store
        .save_profile(&profile)
        .await
        .map_err(|_| ApiError(StatusCode::BAD_REQUEST, "invalid profile"))?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn delete_profile(
    State(state): State<HostState>,
    name: Result<Path<String>, PathRejection>,
) -> Result<StatusCode, ApiError> {
    let name = path_value(name)?;
    let deleted = state
        .store
        .delete_profile(&name)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "profile deletion failed"))?;
    if !deleted {
        return Err(ApiError(StatusCode::NOT_FOUND, "profile not found"));
    }
    Ok(StatusCode::NO_CONTENT)
}
