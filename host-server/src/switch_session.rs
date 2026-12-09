use std::sync::Arc;

use acpc_core::registry::{Harness, Registry};
use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::extract::{json_body, path_value};
use crate::mutation::commit;
use crate::sessions::live_session;
use crate::workspace::stored_workspace_path;
use crate::{ApiError, HostState};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SwitchBody {
    harness: String,
}

pub(crate) async fn switch_session(
    State(state): State<HostState>,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<SwitchBody>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let id = path_value(id)?;
    let body = json_body(body)?;
    commit(async move {
        let live = live_session(&state, id).await?;
        let binding =
            state.store.latest_binding(id).await.map_err(|_| {
                ApiError(StatusCode::INTERNAL_SERVER_ERROR, "session lookup failed")
            })?;
        let cwd = stored_workspace_path(&state.workspace_root, &binding.cwd)
            .await
            .ok_or(ApiError(StatusCode::BAD_REQUEST, "invalid workspace"))?;
        let registry = state
            .registry
            .refresh()
            .await
            .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "registry unavailable"))?;
        if !matches!(registry.harness(&body.harness), Ok(Harness::Stdio { .. })) {
            return Err(ApiError(
                StatusCode::BAD_REQUEST,
                "unknown or unsupported harness",
            ));
        }
        let local = Registry {
            harnesses: registry
                .harnesses
                .iter()
                .filter(|(_, harness)| matches!(harness, Harness::Stdio { .. }))
                .map(|(id, harness)| (id.clone(), harness.clone()))
                .collect(),
            handoff: registry.handoff.clone(),
            additional_directories: Vec::new(),
        };
        live.switch_local_harness(Arc::new(local), cwd, body.harness.clone())
            .await
            .map_err(|_| ApiError(StatusCode::CONFLICT, "harness switch not completed"))?;
        Ok(Json(json!({"harness":body.harness})))
    })
    .await
}
