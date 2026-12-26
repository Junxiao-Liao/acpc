rust_i18n::i18n!("locales");

mod auth;
#[cfg(feature = "hosted")]
pub(crate) mod cloud_catalog;
#[cfg(feature = "hosted")]
mod config_file;
mod event_cursor;
mod extract;
#[cfg(feature = "hosted")]
pub mod hosted_auth;
#[cfg(feature = "hosted")]
mod hosted_live;
#[cfg(all(feature = "hosted", target_os = "linux"))]
pub mod hosted_runtime;
#[cfg(feature = "hosted")]
mod hosted_stream;
mod local_routes;
mod mutation;
#[cfg(feature = "hosted")]
mod remote_works;
#[cfg(all(feature = "hosted", target_os = "linux"))]
mod secret_chats;
#[cfg(feature = "hosted")]
mod server_log;
mod strings;
#[cfg(feature = "hosted")]
mod web_push;

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use acpc_core::workspace_files::WorkspaceFileIndex;
use acpc_core::{LiveSession, LocalEventStore};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Router, middleware};
use tokio::sync::{Mutex, RwLock};
use uuid::Uuid;

use crate::auth::authorize;
use crate::local_routes::login_routes::LoginAttempts;

#[cfg(feature = "hosted")]
pub(crate) const MESSAGE_BODY_BYTES: usize = 8 * 1024 * 1024;

type FileIndexCache = BTreeMap<PathBuf, (Instant, Arc<WorkspaceFileIndex>)>;

#[derive(Clone)]
pub struct HostState {
    store: LocalEventStore,
    workspace_root: PathBuf,
    skills_root: Option<PathBuf>,
    pub(crate) sessions: Arc<Mutex<BTreeMap<Uuid, LiveSession>>>,
    login_attempts: LoginAttempts,
    pub(crate) file_indexes: Arc<Mutex<FileIndexCache>>,
    pub(crate) file_index_locks: Arc<Mutex<BTreeMap<PathBuf, Arc<Mutex<()>>>>>,
    local_lifecycle: Arc<RwLock<bool>>,
    token: Arc<str>,
    authority: Arc<str>,
}

impl HostState {
    pub fn new(
        store: LocalEventStore,
        workspace_root: PathBuf,
        skills_root: Option<PathBuf>,
        token: String,
        address: SocketAddr,
    ) -> Self {
        Self {
            store,
            workspace_root,
            skills_root,
            sessions: Arc::new(Mutex::new(BTreeMap::new())),
            login_attempts: LoginAttempts::default(),
            file_indexes: Arc::new(Mutex::new(BTreeMap::new())),
            file_index_locks: Arc::new(Mutex::new(BTreeMap::new())),
            local_lifecycle: Arc::new(RwLock::new(false)),
            token: Arc::from(token),
            authority: Arc::from(address.to_string()),
        }
    }
}

pub struct ApiError(pub StatusCode, pub &'static str);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let Self(status, text) = self;
        (status, localized_text(text)).into_response()
    }
}

#[cfg(feature = "hosted")]
const LONGEST_REASON: usize = 300;

#[derive(Clone)]
pub struct DetailedError(pub StatusCode, pub String);

impl DetailedError {
    pub fn message(status: StatusCode, text: impl Into<String>) -> Self {
        Self(status, localized_text(&text.into()))
    }
}

#[cfg(feature = "hosted")]
impl DetailedError {
    pub(crate) fn because(
        status: StatusCode,
        failure: &str,
        reason: impl std::fmt::Display,
    ) -> Self {
        let reason = reason.to_string();
        let failure = localized_text(failure);
        acpc_core::diagnostics::log_error(
            "host",
            &failure,
            &reason,
            &acpc_core::diagnostics::LogFields::new(),
        );
        let reason: String = acpc_core::diagnostics::redact_secrets(&reason)
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or_default()
            .chars()
            .take(LONGEST_REASON)
            .collect();
        if reason.is_empty() {
            return Self(status, failure);
        }
        let text = rust_i18n::t!(strings::FAILED_BECAUSE, failure = failure, reason = reason);
        Self(status, text.into_owned())
    }
}

impl From<ApiError> for DetailedError {
    fn from(error: ApiError) -> Self {
        Self(error.0, localized_text(error.1))
    }
}

pub(crate) fn localized_text(text: &str) -> String {
    crate::_rust_i18n_try_translate(&rust_i18n::locale(), text)
        .map_or_else(|| text.to_owned(), |text| text.into_owned())
}

impl IntoResponse for DetailedError {
    fn into_response(self) -> Response {
        (self.0, self.1).into_response()
    }
}

pub fn router(state: HostState) -> Router {
    Router::new()
        .merge(session_api())
        .merge(catalog_api())
        .merge(login_api())
        .route_layer(middleware::from_fn_with_state(state.clone(), authorize))
        .layer(axum::extract::DefaultBodyLimit::max(80 * 1024))
        .with_state(state)
}

fn catalog_api() -> Router<HostState> {
    Router::new()
        .route(
            "/api/harnesses",
            axum::routing::get(local_routes::local_catalog::harnesses),
        )
        .route(
            "/api/harnesses/registry",
            axum::routing::get(local_routes::local_catalog::registry_catalog),
        )
        .route(
            "/api/harnesses/registry/sync",
            axum::routing::post(local_routes::local_catalog::sync_registry),
        )
        .route(
            "/api/harnesses/probe",
            axum::routing::post(local_routes::local_catalog::probe_harness_config),
        )
        .route(
            "/api/harnesses/{id}",
            axum::routing::put(local_routes::local_catalog::upsert_harness)
                .delete(local_routes::local_catalog::delete_harness),
        )
        .route(
            "/api/settings",
            axum::routing::get(local_routes::local_catalog::get_settings)
                .put(local_routes::local_catalog::save_settings),
        )
        .route(
            "/api/tier-setup",
            axum::routing::get(local_routes::local_catalog::tier_setup)
                .put(local_routes::local_catalog::save_tier_setup),
        )
        .route(
            "/api/profiles",
            axum::routing::get(local_routes::local_catalog::list_profiles),
        )
        .route(
            "/api/profiles/{name}",
            axum::routing::put(local_routes::local_catalog::save_profile)
                .delete(local_routes::local_catalog::delete_profile),
        )
        .route(
            "/api/skills",
            axum::routing::get(local_routes::login_routes::list_skills),
        )
}

fn login_api() -> Router<HostState> {
    Router::new()
        .route(
            "/api/harnesses/{id}/login",
            axum::routing::post(local_routes::login_routes::start_harness_login),
        )
        .route(
            "/api/harnesses/{id}/login/{attempt_id}",
            axum::routing::get(local_routes::login_routes::poll_harness_login)
                .delete(local_routes::login_routes::cancel_harness_login),
        )
}

fn session_api() -> Router<HostState> {
    Router::new()
        .route(
            "/api/sessions",
            axum::routing::post(local_routes::sessions::create_session)
                .get(local_routes::local_catalog::local_sessions),
        )
        .route(
            "/api/attention",
            axum::routing::get(local_routes::routes::attention),
        )
        .route(
            "/api/sessions/{id}",
            axum::routing::delete(local_routes::sessions::delete_session),
        )
        .route(
            "/api/sessions/{id}/release",
            axum::routing::post(local_routes::sessions::release_session),
        )
        .route(
            "/api/sessions/{id}/resume",
            axum::routing::post(local_routes::resume_session::resume_session),
        )
        .route(
            "/api/sessions/{id}/switch",
            axum::routing::post(local_routes::switch_session::switch_session),
        )
        .route(
            "/api/sessions/{id}/files",
            axum::routing::get(local_routes::files::session_files),
        )
        .route(
            "/api/sessions/{id}/controls",
            axum::routing::get(local_routes::login_routes::session_controls),
        )
        .route(
            "/api/sessions/{id}/models",
            axum::routing::get(local_routes::login_routes::search_session_models),
        )
        .route(
            "/api/sessions/{id}/model",
            axum::routing::post(local_routes::login_routes::set_session_model),
        )
        .route(
            "/api/sessions/{id}/effort",
            axum::routing::post(local_routes::login_routes::set_session_effort),
        )
        .route(
            "/api/sessions/{id}/mode",
            axum::routing::post(local_routes::login_routes::set_session_mode),
        )
        .route(
            "/api/sessions/{id}/prompts",
            axum::routing::post(local_routes::routes::submit_prompt),
        )
        .route(
            "/api/sessions/{id}/turns/{turn_id}/cancel",
            axum::routing::post(local_routes::routes::cancel_turn),
        )
        .route(
            "/api/sessions/{id}/decisions",
            axum::routing::get(local_routes::routes::decisions),
        )
        .route(
            "/api/sessions/{id}/permissions/{decision_id}",
            axum::routing::post(local_routes::routes::resolve_permission),
        )
        .route(
            "/api/sessions/{id}/forms/{decision_id}",
            axum::routing::get(local_routes::routes::get_form)
                .post(local_routes::routes::resolve_form),
        )
        .route(
            "/api/sessions/{id}/history",
            axum::routing::get(local_routes::routes::history),
        )
        .route(
            "/api/sessions/{id}/events",
            axum::routing::get(local_routes::routes::events),
        )
        .route(
            "/api/sessions/{id}/stream",
            axum::routing::get(local_routes::stream::stream_events),
        )
        .route(
            "/api/sessions/{id}/ws",
            axum::routing::get(local_routes::websocket::stream_events),
        )
}
