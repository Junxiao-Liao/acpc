use acpc_core::{HarnessNameTaken, HarnessNotFound};

use super::{
    Deserialize, DetailedError, HARNESS_COMMAND_EMPTY, HARNESS_DELETION_FAILED, HARNESS_NOT_FOUND,
    HARNESSES_UNAVAILABLE, Harness, HostState, INVALID_HARNESS_CONFIGURATION, Json, JsonRejection,
    Path, PathRejection, REGISTRY_CACHE_UNAVAILABLE, REGISTRY_SYNC_FAILED, RegistryCatalogSnapshot,
    State, StatusCode, Value, cached_registry_catalog, commands_on_this_computer, json, json_body,
    path_value, probe_harness_auto, record_model_effort_options, sync_official_registry, t,
};

#[derive(Deserialize)]
pub(crate) struct ProbeHarnessRequest {
    #[serde(default)]
    harness_id: Option<String>,
    #[serde(flatten)]
    harness: Harness,
}

#[derive(Deserialize)]
pub(crate) struct RenameHarnessRequest {
    id: String,
    harness: Harness,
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
    let commands = harnesses
        .values()
        .map(|harness| harness.command.clone())
        .collect();
    let installed = commands_on_this_computer(commands)
        .await
        .unwrap_or_else(|_| vec![true; harnesses.len()]);
    let items: Vec<Value> = harnesses
        .into_iter()
        .zip(installed)
        .map(|((id, harness), installed)| {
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
                "installed": installed,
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
                "sign_in_required": result.sign_in_required,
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

pub(crate) async fn rename_harness(
    State(state): State<HostState>,
    id: Result<Path<String>, PathRejection>,
    body: Result<Json<RenameHarnessRequest>, JsonRejection>,
) -> Result<StatusCode, DetailedError> {
    let previous_id = path_value(id)?;
    let request = json_body(body)?;
    state
        .store
        .save_harness_under_free_name(Some(&previous_id), &request.id, &request.harness)
        .await
        .map_err(|error| {
            if error.is::<HarnessNotFound>() {
                DetailedError::message(StatusCode::NOT_FOUND, error.to_string())
            } else if error.is::<HarnessNameTaken>() {
                DetailedError::message(StatusCode::CONFLICT, error.to_string())
            } else {
                DetailedError::message(
                    StatusCode::BAD_REQUEST,
                    t!(INVALID_HARNESS_CONFIGURATION, error = error).into_owned(),
                )
            }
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
