rust_i18n::i18n!("locales");

#[cfg(all(feature = "hosted", target_os = "linux"))]
mod administration;
#[cfg(all(feature = "hosted", target_os = "linux"))]
pub mod agent_gateway;
mod auth;
#[cfg(all(feature = "hosted", target_os = "linux"))]
pub(crate) mod cloud_catalog;
#[cfg(all(feature = "hosted", target_os = "linux"))]
mod config_file;
#[cfg(all(feature = "hosted", target_os = "linux"))]
mod downloads;
mod event_cursor;
mod extract;
#[cfg(all(feature = "hosted", target_os = "linux"))]
mod harnesses;
#[cfg(all(feature = "hosted", target_os = "linux"))]
pub mod health;
#[cfg(all(feature = "hosted", target_os = "linux"))]
pub mod hosted_auth;
#[cfg(all(feature = "hosted", target_os = "linux"))]
mod hosted_live;
#[cfg(all(feature = "hosted", target_os = "linux"))]
pub mod hosted_runtime;
#[cfg(all(feature = "hosted", target_os = "linux"))]
mod hosted_stream;
mod local_routes;
mod mutation;
#[cfg(all(feature = "hosted", target_os = "linux"))]
mod remote_works;
mod request_timing;
#[cfg(all(feature = "hosted", target_os = "linux"))]
mod secret_chats;
#[cfg(all(feature = "hosted", target_os = "linux"))]
pub mod server_folder;
#[cfg(all(feature = "hosted", target_os = "linux"))]
mod server_log;
#[cfg(all(feature = "hosted", target_os = "linux"))]
mod server_space;
mod strings;
#[cfg(all(feature = "hosted", target_os = "linux"))]
pub mod web_app;
#[cfg(all(feature = "hosted", target_os = "linux"))]
mod web_push;

#[cfg(all(feature = "hosted", target_os = "linux"))]
use server_log::keep_failure;

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use acpc_core::workspace_file_scans::WorkspaceFileScans;
use acpc_core::{LiveSession, LocalEventStore};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Router, middleware};
use tokio::sync::Mutex;
use tokio_util::task::TaskTracker;
use uuid::Uuid;

use crate::auth::authorize;
use crate::local_routes::login_routes::LoginAttempts;

pub(crate) const MESSAGE_BODY_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone)]
pub struct HostState {
    store: LocalEventStore,
    workspace_root: PathBuf,
    skills_root: Option<PathBuf>,
    pub(crate) sessions: Arc<Mutex<BTreeMap<Uuid, LiveSession>>>,
    login_attempts: LoginAttempts,
    file_scans: WorkspaceFileScans,
    session_operations: TaskTracker,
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
            file_scans: WorkspaceFileScans::default(),
            session_operations: TaskTracker::new(),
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

const LONGEST_REASON: usize = 16 * 1024;

#[derive(Clone)]
pub struct DetailedError(pub StatusCode, pub String);

impl DetailedError {
    pub fn message(status: StatusCode, text: impl Into<String>) -> Self {
        Self(status, localized_text(&text.into()))
    }

    pub(crate) fn because(
        status: StatusCode,
        failure: &str,
        error: impl Into<anyhow::Error>,
    ) -> Self {
        let error = error.into();
        let reason = format!("{error:#}");
        let failure = localized_text(failure);
        acpc_core::diagnostics::log_failure(
            "host",
            &failure,
            &failure,
            &error,
            acpc_core::diagnostics::LogFields::new(),
        );
        keep_failure(&failure, &reason);
        let reason = last_lines(&acpc_core::diagnostics::redact_secrets(&reason));
        if reason.is_empty() {
            return Self(status, failure);
        }
        let text = rust_i18n::t!(strings::FAILED_BECAUSE, failure = failure, reason = reason);
        Self(status, text.into_owned())
    }
}

#[cfg(not(all(feature = "hosted", target_os = "linux")))]
const fn keep_failure(_failure: &str, _reason: &str) {}

fn last_lines(reason: &str) -> String {
    let reason = reason.trim();
    let start = reason.ceil_char_boundary(reason.len().saturating_sub(LONGEST_REASON));
    match reason.get(start..) {
        Some(kept) if start > 0 => {
            format!("{}\n{kept}", rust_i18n::t!(strings::EARLIER_LINES_LEFT_OUT))
        }
        _ => reason.to_owned(),
    }
}

impl From<ApiError> for DetailedError {
    fn from(error: ApiError) -> Self {
        Self(error.0, localized_text(error.1))
    }
}

pub(crate) fn localized_text(text: &str) -> String {
    crate::_rust_i18n_try_translate(&rust_i18n::locale(), text)
        .map_or_else(|| text.to_owned(), std::borrow::Cow::into_owned)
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
        .route_layer(middleware::from_fn(request_timing::time_request))
        .layer(axum::extract::DefaultBodyLimit::max(MESSAGE_BODY_BYTES))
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
            "/api/harnesses/{id}/rename",
            axum::routing::post(local_routes::local_catalog::rename_harness),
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
            "/api/sessions/{id}/boards",
            axum::routing::get(local_routes::boards::list),
        )
        .route(
            "/api/sessions/{id}/boards/{board}/posts",
            axum::routing::get(local_routes::boards::read).post(local_routes::boards::post),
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
}
