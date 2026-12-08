use acpc_core::registry::Harness;
use acpc_protocol::local_sessions::LocalSessionSummary;
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde_json::{Value, json};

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
    let registry = state
        .registry
        .refresh()
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "registry unavailable"))?;
    let harnesses = registry
        .harnesses
        .iter()
        .filter(|(_, harness)| matches!(harness, Harness::Stdio { .. }))
        .map(|(id, _)| json!({"id":id}))
        .collect::<Vec<_>>();
    Ok(Json(json!(harnesses)))
}
