use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use acpc_core::workspace_files::{
    WorkspaceFileIndex, scan_workspace_files, search_workspace_files,
};
use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{Json, Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::extract::{path_value, query_value};
use crate::local_routes::sessions::live_session;
use crate::local_routes::workspace::stored_workspace_path;
use crate::strings::{
    FILE_SEARCH_UNAVAILABLE, INVALID_FILE_QUERY, INVALID_WORKSPACE, SESSION_LOOKUP_FAILED,
};
use crate::{ApiError, HostState};

const FILE_INDEX_TTL: Duration = Duration::from_secs(30);
const FILE_SCAN_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_FILE_QUERY_CHARS: usize = 240;
const MAX_FILE_INDEX_ROOTS: usize = 8;

#[derive(Deserialize)]
pub(crate) struct WorkspaceFilesQuery {
    pub(crate) q: Option<String>,
    pub(crate) limit: Option<usize>,
}

pub(crate) fn invalid_file_query(query: &str) -> bool {
    if query.chars().count() > MAX_FILE_QUERY_CHARS || query.contains('\0') {
        return true;
    }
    if query.starts_with('/') || query.starts_with('\\') {
        return true;
    }
    if let [first, second, ..] = query.as_bytes()
        && first.is_ascii_alphabetic()
        && *second == b':'
    {
        return true;
    }
    query.split(['/', '\\']).any(|component| component == "..")
}

async fn cached_file_index(
    state: &HostState,
    root: PathBuf,
) -> Result<Arc<WorkspaceFileIndex>, ApiError> {
    {
        let cache = state.file_indexes.lock().await;
        if let Some((loaded_at, index)) = cache.get(&root)
            && loaded_at.elapsed() < FILE_INDEX_TTL
        {
            return Ok(Arc::clone(index));
        }
    }
    let scan_lock = {
        let mut locks = state.file_index_locks.lock().await;
        Arc::clone(
            locks
                .entry(root.clone())
                .or_insert_with(|| Arc::new(Mutex::new(()))),
        )
    };
    let _scan_guard = scan_lock.lock().await;
    {
        let cache = state.file_indexes.lock().await;
        if let Some((loaded_at, index)) = cache.get(&root)
            && loaded_at.elapsed() < FILE_INDEX_TTL
        {
            return Ok(Arc::clone(index));
        }
    }
    let cancellation = CancellationToken::new();
    let scan_cancellation = cancellation.clone();
    let scan_root = root.clone();
    let scan =
        tokio::task::spawn_blocking(move || scan_workspace_files(&scan_root, &scan_cancellation));
    let outcome = match tokio::time::timeout(FILE_SCAN_TIMEOUT, scan).await {
        Ok(Ok(Ok(index))) => Ok(index),
        Ok(Ok(Err(_))) | Ok(Err(_)) | Err(_) => {
            cancellation.cancel();
            Err(ApiError(
                StatusCode::INTERNAL_SERVER_ERROR,
                FILE_SEARCH_UNAVAILABLE,
            ))
        }
    };
    let outcome = outcome?;
    let index = Arc::new(outcome);
    let mut cache = state.file_indexes.lock().await;
    if cache.len() >= MAX_FILE_INDEX_ROOTS
        && !cache.contains_key(&root)
        && let Some(oldest) = cache
            .iter()
            .max_by_key(|(_, (loaded_at, _))| loaded_at.elapsed())
            .map(|(path, _)| path.clone())
    {
        cache.remove(&oldest);
    }
    cache.insert(root, (Instant::now(), Arc::clone(&index)));
    Ok(index)
}

pub(crate) async fn session_files(
    State(state): State<HostState>,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<WorkspaceFilesQuery>, QueryRejection>,
) -> Result<Json<Value>, ApiError> {
    let id = path_value(id)?;
    let query = query_value(query)?;
    let q = query.q.unwrap_or_default();
    if invalid_file_query(&q) {
        return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_FILE_QUERY));
    }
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
    let index = cached_file_index(&state, root).await?;
    let matches = search_workspace_files(&index, &q, limit);
    let files = matches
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
        "truncated": index.truncated,
        "visited": index.visited,
    })))
}
