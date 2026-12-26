use std::sync::Arc;

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::extract::{json_body, path_value};
use crate::local_routes::sessions::live_session;
use crate::local_routes::workspace::stored_workspace_path;
use crate::mutation::commit;
use crate::strings::{
    HARNESS_SWITCH_NOT_COMPLETED, INVALID_WORKSPACE, REGISTRY_UNAVAILABLE, SESSION_LOOKUP_FAILED,
    UNKNOWN_OR_UNSUPPORTED_HARNESS,
};
use crate::{ApiError, DetailedError, HostState};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SwitchBody {
    harness: String,
}

pub(crate) async fn switch_session(
    State(state): State<HostState>,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<SwitchBody>, JsonRejection>,
) -> Result<Json<Value>, DetailedError> {
    let id = path_value(id)?;
    let body = json_body(body)?;
    commit(async move {
        let live = live_session(&state, id).await?;
        let binding = state
            .store
            .latest_binding(id)
            .await
            .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, SESSION_LOOKUP_FAILED))?;
        let cwd = stored_workspace_path(&state.workspace_root, &binding.cwd)
            .await
            .ok_or(ApiError(StatusCode::BAD_REQUEST, INVALID_WORKSPACE))?;
        let registry = state
            .store
            .load_registry()
            .await
            .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, REGISTRY_UNAVAILABLE))?;
        if registry.harness(&body.harness).is_err() {
            return Err(ApiError(StatusCode::BAD_REQUEST, UNKNOWN_OR_UNSUPPORTED_HARNESS).into());
        }
        live.switch_local_harness(Arc::new(registry), cwd, body.harness.clone())
            .await
            .map_err(|error| {
                DetailedError::because(StatusCode::CONFLICT, HARNESS_SWITCH_NOT_COMPLETED, error)
            })?;
        Ok(Json(json!({"harness":body.harness})))
    })
    .await
}
