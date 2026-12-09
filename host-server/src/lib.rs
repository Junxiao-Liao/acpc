mod auth;
pub(crate) mod cloud_catalog;
mod event_cursor;
mod extract;
pub mod hosted_auth;
#[cfg(target_os = "linux")]
pub mod hosted_runtime;
#[cfg(any(target_os = "linux", feature = "cloud-catalog"))]
mod hosted_stream;
mod local_catalog;
mod local_lifecycle;
mod mutation;
mod resume_session;
mod routes;
#[cfg(target_os = "linux")]
mod secret_chats;
mod sessions;
mod stream;
mod switch_session;
mod websocket;
mod workspace;

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use acpc_core::registry_file::RegistrySource;
use acpc_core::{LiveSession, LocalEventStore};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Router, middleware};
use tokio::sync::{Mutex, RwLock};
use uuid::Uuid;

use crate::auth::authorize;

#[derive(Clone)]
pub struct HostState {
    registry: Arc<RegistrySource>,
    store: LocalEventStore,
    workspace_root: PathBuf,
    sessions: Arc<Mutex<BTreeMap<Uuid, LiveSession>>>,
    local_lifecycle: Arc<RwLock<bool>>,
    token: Arc<str>,
    authority: Arc<str>,
}

impl HostState {
    pub fn new(
        registry: RegistrySource,
        store: LocalEventStore,
        workspace_root: PathBuf,
        token: String,
        address: SocketAddr,
    ) -> Self {
        Self {
            registry: Arc::new(registry),
            store,
            workspace_root,
            sessions: Arc::new(Mutex::new(BTreeMap::new())),
            local_lifecycle: Arc::new(RwLock::new(false)),
            token: Arc::from(token),
            authority: Arc::from(address.to_string()),
        }
    }
}

pub struct ApiError(pub StatusCode, pub &'static str);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, self.1).into_response()
    }
}

pub fn router(state: HostState) -> Router {
    Router::new()
        .route(
            "/api/sessions",
            axum::routing::post(sessions::create_session).get(local_catalog::local_sessions),
        )
        .route(
            "/api/harnesses",
            axum::routing::get(local_catalog::harnesses),
        )
        .route(
            "/api/sessions/{id}",
            axum::routing::delete(sessions::delete_session),
        )
        .route(
            "/api/sessions/{id}/resume",
            axum::routing::post(resume_session::resume_session),
        )
        .route(
            "/api/sessions/{id}/switch",
            axum::routing::post(switch_session::switch_session),
        )
        .route(
            "/api/sessions/{id}/prompts",
            axum::routing::post(routes::submit_prompt),
        )
        .route(
            "/api/sessions/{id}/turns/{turn_id}/cancel",
            axum::routing::post(routes::cancel_turn),
        )
        .route(
            "/api/sessions/{id}/decisions",
            axum::routing::get(routes::decisions),
        )
        .route(
            "/api/sessions/{id}/permissions/{decision_id}",
            axum::routing::post(routes::resolve_permission),
        )
        .route(
            "/api/sessions/{id}/forms/{decision_id}",
            axum::routing::post(routes::resolve_form),
        )
        .route(
            "/api/sessions/{id}/events",
            axum::routing::get(routes::events),
        )
        .route(
            "/api/sessions/{id}/stream",
            axum::routing::get(stream::stream_events),
        )
        .route(
            "/api/sessions/{id}/ws",
            axum::routing::get(websocket::stream_events),
        )
        .route_layer(middleware::from_fn_with_state(state.clone(), authorize))
        .layer(axum::extract::DefaultBodyLimit::max(80 * 1024))
        .with_state(state)
}
