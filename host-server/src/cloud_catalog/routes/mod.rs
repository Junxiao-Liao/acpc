use axum::extract::Extension;
use axum::{Router, routing};

use crate::cloud_catalog::store::CloudCatalog;
use crate::hosted_auth::HostedAuth;

mod chats;
mod controls;
mod projects;
mod stream;

pub(super) fn catalog_router(catalog: CloudCatalog) -> Router<HostedAuth> {
    let router = Router::new()
        .route(
            "/api/cloud/projects",
            routing::post(projects::create_project).get(projects::list_projects),
        )
        .route(
            "/api/cloud/projects/{id}",
            routing::patch(projects::update_project).delete(projects::delete_project),
        )
        .route(
            "/api/cloud/projects/{id}/files",
            routing::post(projects::add_project_file).get(projects::list_project_files),
        )
        .route(
            "/api/cloud/projects/{id}/files/{file_id}",
            routing::get(projects::project_file).delete(projects::delete_project_file),
        )
        .route(
            "/api/cloud/catalog/changes",
            routing::get(super::change_stream::changes),
        )
        .route("/api/cloud/targets", routing::get(controls::cloud_targets))
        .route(
            "/api/cloud/chats",
            routing::post(chats::create_chat).get(chats::list_chats),
        )
        .route("/api/cloud/chats/{id}", routing::delete(chats::delete_chat))
        .route(
            "/api/cloud/chats/{id}/events",
            routing::get(stream::chat_events),
        )
        .route(
            "/api/cloud/chats/{id}/stream",
            routing::get(stream::chat_stream),
        )
        .route(
            "/api/cloud/chats/{id}/ws",
            routing::get(stream::chat_websocket),
        )
        .route(
            "/api/cloud/chats/{id}/targets",
            routing::get(controls::chat_targets),
        )
        .route(
            "/api/cloud/chats/{id}/history",
            routing::get(stream::chat_history),
        )
        .route(
            "/api/cloud/chats/{id}/switch",
            routing::post(controls::switch_chat),
        )
        .route(
            "/api/cloud/chats/{id}/effort",
            routing::post(controls::set_chat_effort),
        );
    configure_turns(router).layer(Extension(catalog))
}

#[cfg(target_os = "linux")]
fn configure_turns(router: Router<HostedAuth>) -> Router<HostedAuth> {
    router
        .route(
            "/api/cloud/chats/{id}/attempt",
            routing::get(crate::cloud_catalog::chat_turns::attempt_preview::get_attempt),
        )
        .route(
            "/api/cloud/chats/{id}/preview",
            routing::get(crate::cloud_catalog::chat_turns::attempt_preview::preview),
        )
        .route(
            "/api/cloud/chats/{id}/prompts",
            routing::post(crate::cloud_catalog::turn::submit),
        )
        .route(
            "/api/cloud/chats/{id}/attempts/{attempt}/cancel",
            routing::post(crate::cloud_catalog::turn::cancel),
        )
}

#[cfg(not(target_os = "linux"))]
fn configure_turns(router: Router<HostedAuth>) -> Router<HostedAuth> {
    router
}
