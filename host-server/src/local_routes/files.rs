use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{Json, Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::extract::{path_value, query_value};
use crate::local_routes::sessions::live_session;
use crate::local_routes::workspace::stored_workspace_path;
use crate::strings::{INVALID_WORKSPACE, SESSION_LOOKUP_FAILED};
use crate::{ApiError, HostState};

#[derive(Deserialize)]
pub(crate) struct WorkspaceFilesQuery {
    pub(crate) q: Option<String>,
    pub(crate) limit: Option<usize>,
}

pub(crate) async fn session_files(
    State(state): State<HostState>,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<WorkspaceFilesQuery>, QueryRejection>,
) -> Result<Json<Value>, ApiError> {
    let id = path_value(id)?;
    let query = query_value(query)?;
    let q = query.q.unwrap_or_default();
    let limit = query.limit.unwrap_or(100).clamp(1, 100);
    let _session = live_session(&state, id).await?;
    let binding = state
        .store
        .latest_binding(id)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, SESSION_LOOKUP_FAILED))?;
    let root = stored_workspace_path(&state.workspace_root, &binding.cwd)
        .await
        .ok_or(ApiError(StatusCode::BAD_REQUEST, INVALID_WORKSPACE))?;
    let found = state.file_scans.search(&root, &q, limit).await;
    let files = found
        .matches
        .iter()
        .map(|entry| {
            json!({
                "path": entry.path.as_str(),
                "deprioritized": entry.deprioritized,
            })
        })
        .collect::<Vec<_>>();
    Ok(Json(json!({
        "files": files,
        "truncated": found.truncated,
        "scanning": found.scanning,
        "visited": found.visited,
    })))
}
