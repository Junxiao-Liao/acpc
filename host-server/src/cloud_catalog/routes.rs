use acpc_protocol::events::SessionEvent;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::ws::WebSocketUpgrade;
use axum::extract::{Extension, Json, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::{Router, routing};
use uuid::Uuid;

use super::page::{self, PageQuery};
use super::records::{
    ChatEffortInput, ChatInput, ChatRecord, ChatSwitchInput, ProjectFileInput, ProjectFileRecord,
    ProjectInput, ProjectRecord, ProjectUpdateInput, valid_file_name, valid_optional_identifier,
    valid_title,
};
use super::store::CloudCatalog;
use super::strings::{
    HOSTED_RUNTIME_UNAVAILABLE, INVALID_DEFAULT_HARNESS, INVALID_DEFAULT_MODEL,
    INVALID_FILE_CONTENT, INVALID_FILE_NAME, INVALID_INSTRUCTIONS, INVALID_TITLE,
};
#[cfg(target_os = "linux")]
use super::strings::{
    HOSTED_TARGET_LAUNCH_OR_MODEL_VALIDATION_FAILED, INVALID_HARNESS, INVALID_MODEL,
    PROJECT_DEFAULT_MODEL_HAS_NO_HOSTED_TARGET, REQUESTED_HOSTED_TARGET_UNAVAILABLE,
    REQUESTED_MODEL_UNAVAILABLE_FOR_TARGET,
};
use crate::ApiError;
use crate::event_cursor::{EventsQuery, parse_cursor};
use crate::extract::{json_body, path_value, query_value};
use crate::hosted_auth::{self, HostedAuth};
use crate::mutation::commit;
use crate::strings::INVALID_REPLAY_CURSOR;
#[cfg(target_os = "linux")]
use crate::strings::INVALID_THOUGHT_LEVEL;
use crate::{hosted_stream, hosted_stream::StreamAccess};

pub(super) fn catalog_router(catalog: CloudCatalog) -> Router<HostedAuth> {
    let router = Router::new()
        .route(
            "/api/cloud/projects",
            routing::post(create_project).get(list_projects),
        )
        .route(
            "/api/cloud/projects/{id}",
            routing::patch(update_project).delete(delete_project),
        )
        .route(
            "/api/cloud/projects/{id}/files",
            routing::post(add_project_file).get(list_project_files),
        )
        .route(
            "/api/cloud/projects/{id}/files/{file_id}",
            routing::delete(delete_project_file),
        )
        .route(
            "/api/cloud/catalog/changes",
            routing::get(super::change_stream::changes),
        )
        .route("/api/cloud/targets", routing::get(cloud_targets))
        .route(
            "/api/cloud/chats",
            routing::post(create_chat).get(list_chats),
        )
        .route("/api/cloud/chats/{id}", routing::delete(delete_chat))
        .route("/api/cloud/chats/{id}/events", routing::get(chat_events))
        .route("/api/cloud/chats/{id}/stream", routing::get(chat_stream))
        .route("/api/cloud/chats/{id}/ws", routing::get(chat_websocket))
        .route("/api/cloud/chats/{id}/targets", routing::get(chat_targets))
        .route("/api/cloud/chats/{id}/history", routing::get(chat_history))
        .route("/api/cloud/chats/{id}/switch", routing::post(switch_chat))
        .route(
            "/api/cloud/chats/{id}/effort",
            routing::post(set_chat_effort),
        );
    configure_turns(router).layer(Extension(catalog))
}

#[cfg(target_os = "linux")]
fn configure_turns(router: Router<HostedAuth>) -> Router<HostedAuth> {
    router
        .route(
            "/api/cloud/chats/{id}/attempt",
            routing::get(super::chat_turns::attempts::get_attempt),
        )
        .route(
            "/api/cloud/chats/{id}/preview",
            routing::get(super::chat_turns::attempts::preview),
        )
        .route(
            "/api/cloud/chats/{id}/prompts",
            routing::post(super::turn::submit),
        )
        .layer(Extension(super::turn_admission::TurnAdmission::default()))
}

#[cfg(not(target_os = "linux"))]
fn configure_turns(router: Router<HostedAuth>) -> Router<HostedAuth> {
    router
}

async fn chat_stream(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<EventsQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    let feed = chat_feed(auth, catalog, headers, id, query).await?;
    Ok(hosted_stream::sse(feed))
}

async fn chat_websocket(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<EventsQuery>, QueryRejection>,
    upgrade: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let feed = chat_feed(auth, catalog, headers, id, query).await?;
    Ok(hosted_stream::websocket(upgrade, feed))
}

async fn chat_feed(
    auth: HostedAuth,
    catalog: CloudCatalog,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<EventsQuery>, QueryRejection>,
) -> Result<hosted_stream::HostedFeed, ApiError> {
    let access = StreamAccess::open(auth, &headers).await?;
    let id = path_value(id)?;
    let seq = parse_cursor(query_value(query)?.after_seq, &headers)?;
    let owner = access.owner().to_owned();
    let changes = catalog.watch();
    let initial = catalog.replay(&owner, id, seq).await?;
    Ok(hosted_stream::feed(
        access,
        seq,
        initial,
        changes,
        None,
        move |seq| {
            let catalog = catalog.clone();
            let owner = owner.clone();
            async move { catalog.replay(&owner, id, seq).await }
        },
    ))
}

async fn chat_events(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<EventsQuery>, QueryRejection>,
) -> Result<Json<Vec<SessionEvent>>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let query = query_value(query)?;
    let after_seq = query.after_seq.unwrap_or(0);
    if after_seq < 0 {
        return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_REPLAY_CURSOR));
    }
    let events = catalog.replay(&owner, id, after_seq).await?;
    Ok(Json(events))
}

#[derive(serde::Deserialize)]
pub(super) struct HistoryQuery {
    before: Option<i64>,
}

#[cfg(target_os = "linux")]
async fn chat_history(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<HistoryQuery>, QueryRejection>,
) -> Result<Json<acpc_protocol::history::HistoryPage>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let query = query_value(query)?;
    let page = super::chat_turns::history::history_page(&catalog, &owner, id, query.before).await?;
    Ok(Json(page))
}

#[cfg(not(target_os = "linux"))]
async fn chat_history() -> Result<Json<acpc_protocol::history::HistoryPage>, ApiError> {
    Err(ApiError(StatusCode::NOT_FOUND, HOSTED_RUNTIME_UNAVAILABLE))
}

#[cfg(target_os = "linux")]
async fn cloud_targets(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
) -> Result<Json<super::chat_turns::routing::TargetsResponse>, ApiError> {
    hosted_auth::authenticated_email(&auth, &headers).await?;
    let runtime = auth
        .runtime
        .clone()
        .ok_or(ApiError(StatusCode::NOT_FOUND, HOSTED_RUNTIME_UNAVAILABLE))?;
    let response = super::chat_turns::routing::targets_response(&runtime, None, None)?;
    Ok(Json(response))
}

#[cfg(not(target_os = "linux"))]
async fn cloud_targets() -> Result<Json<serde_json::Value>, ApiError> {
    Err(ApiError(StatusCode::NOT_FOUND, HOSTED_RUNTIME_UNAVAILABLE))
}

#[cfg(target_os = "linux")]
async fn chat_targets(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<super::chat_turns::routing::TargetsResponse>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let runtime = auth
        .runtime
        .clone()
        .ok_or(ApiError(StatusCode::NOT_FOUND, HOSTED_RUNTIME_UNAVAILABLE))?;
    let effective =
        match super::chat_turns::routing::effective_target(&catalog, &runtime, &owner, id).await {
            Ok(effective) => Some(effective),
            Err(error) if error.0 == StatusCode::NOT_FOUND => return Err(error),
            Err(_) => None,
        };
    let discovered = match effective.as_ref() {
        Some(choice) => catalog
            .effort_options(&choice.harness, &choice.model)
            .await
            .ok()
            .flatten()
            .map(|(encoded, current)| {
                (
                    super::chat_turns::routing::parse_effort_options(&encoded),
                    current,
                )
            }),
        None => None,
    };
    let response =
        super::chat_turns::routing::targets_response(&runtime, effective.as_ref(), discovered)?;
    Ok(Json(response))
}

#[cfg(not(target_os = "linux"))]
async fn chat_targets() -> Result<Json<serde_json::Value>, ApiError> {
    Err(ApiError(StatusCode::NOT_FOUND, HOSTED_RUNTIME_UNAVAILABLE))
}

#[cfg(target_os = "linux")]
async fn switch_chat(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    Extension(admission): Extension<super::turn_admission::TurnAdmission>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<ChatSwitchInput>, JsonRejection>,
) -> Result<Json<Vec<SessionEvent>>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let body = json_body(body)?;
    let harness =
        valid_title(&body.harness).ok_or(ApiError(StatusCode::BAD_REQUEST, INVALID_HARNESS))?;
    let model = valid_optional_identifier(body.model)
        .ok_or(ApiError(StatusCode::BAD_REQUEST, INVALID_MODEL))?;
    let runtime = auth
        .runtime
        .clone()
        .ok_or(ApiError(StatusCode::NOT_FOUND, HOSTED_RUNTIME_UNAVAILABLE))?;
    let (_, target) = runtime
        .target(Some(&harness))
        .map_err(|_| ApiError(StatusCode::CONFLICT, REQUESTED_HOSTED_TARGET_UNAVAILABLE))?;
    let model = match model {
        Some(model) if target.models.contains_key(&model) => model,
        Some(_) => {
            return Err(ApiError(
                StatusCode::CONFLICT,
                REQUESTED_MODEL_UNAVAILABLE_FOR_TARGET,
            ));
        }
        None => target.default_model.clone(),
    };
    catalog.chat_exists(&owner, id).await?;
    let target = target.clone();
    commit(async move {
        let _permit = admission.try_acquire(&owner, id)?;
        let probe = runtime
            .start_target(&target, &model, None, false)
            .await
            .map_err(|_| {
                ApiError(
                    StatusCode::BAD_GATEWAY,
                    HOSTED_TARGET_LAUNCH_OR_MODEL_VALIDATION_FAILED,
                )
            })?;
        crate::cloud_catalog::turn::capture_effort_options(
            &probe,
            Some((&catalog, harness.as_str())),
        )
        .await;
        let native_id = probe.native_id.clone();
        probe.shutdown().await;
        super::chat_turns::routing::commit_switch(
            &catalog, &owner, id, &harness, &model, &native_id,
        )
        .await
    })
    .await?;
    Ok(Json(Vec::new()))
}

#[cfg(not(target_os = "linux"))]
async fn switch_chat(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<ChatSwitchInput>, JsonRejection>,
) -> Result<Json<Vec<SessionEvent>>, ApiError> {
    let _ = (auth, headers, path_value(id)?, json_body(body)?);
    Err(ApiError(StatusCode::NOT_FOUND, HOSTED_RUNTIME_UNAVAILABLE))
}

#[cfg(target_os = "linux")]
async fn set_chat_effort(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<ChatEffortInput>, JsonRejection>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let body = json_body(body)?;
    let effort = body.thought_level.trim().to_owned();
    if effort.is_empty() || effort.len() > 120 {
        return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_THOUGHT_LEVEL));
    }
    if auth.runtime.is_none() {
        return Err(ApiError(StatusCode::NOT_FOUND, HOSTED_RUNTIME_UNAVAILABLE));
    }
    catalog.chat_exists(&owner, id).await?;
    commit(async move {
        catalog.set_chat_effort(&owner, id, &effort).await?;
        Ok(Json(serde_json::json!({"thought_level": effort})))
    })
    .await
}

#[cfg(not(target_os = "linux"))]
async fn set_chat_effort() -> Result<Json<serde_json::Value>, ApiError> {
    Err(ApiError(StatusCode::NOT_FOUND, HOSTED_RUNTIME_UNAVAILABLE))
}

async fn create_project(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    body: Result<Json<ProjectInput>, JsonRejection>,
) -> Result<(StatusCode, Json<ProjectRecord>), ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let body = json_body(body)?;
    let title = valid_title(&body.title).ok_or(ApiError(StatusCode::BAD_REQUEST, INVALID_TITLE))?;
    let instructions = validate_instructions(body.instructions.unwrap_or_default())?;
    let default_harness = valid_optional_identifier(body.default_harness)
        .ok_or(ApiError(StatusCode::BAD_REQUEST, INVALID_DEFAULT_HARNESS))?;
    let default_model = valid_optional_identifier(body.default_model)
        .ok_or(ApiError(StatusCode::BAD_REQUEST, INVALID_DEFAULT_MODEL))?;
    validate_project_defaults(&auth, default_harness.as_deref(), default_model.as_deref())?;
    let record = commit(async move {
        catalog
            .create_project(owner, title, instructions, default_harness, default_model)
            .await
    })
    .await?;
    Ok((StatusCode::CREATED, Json(record)))
}

async fn update_project(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<ProjectUpdateInput>, JsonRejection>,
) -> Result<Json<ProjectRecord>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let body = json_body(body)?;
    let instructions = body.instructions.map(validate_instructions).transpose()?;
    let default_harness = match body.default_harness {
        Some(value) => Some(
            valid_optional_identifier(value)
                .ok_or(ApiError(StatusCode::BAD_REQUEST, INVALID_DEFAULT_HARNESS))?,
        ),
        None => None,
    };
    let default_model = match body.default_model {
        Some(value) => Some(
            valid_optional_identifier(value)
                .ok_or(ApiError(StatusCode::BAD_REQUEST, INVALID_DEFAULT_MODEL))?,
        ),
        None => None,
    };
    let (current_harness, current_model) = catalog.project_defaults(&owner, id).await?;
    let merged_harness = match &default_harness {
        Some(value) => value.clone(),
        None => current_harness,
    };
    let merged_model = match &default_model {
        Some(value) => value.clone(),
        None => current_model,
    };
    validate_project_defaults(&auth, merged_harness.as_deref(), merged_model.as_deref())?;
    let record = commit(async move {
        catalog
            .update_project(owner, id, instructions, default_harness, default_model)
            .await
    })
    .await?;
    Ok(Json(record))
}

async fn list_projects(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    query: Result<Query<PageQuery>, QueryRejection>,
) -> Result<Json<Vec<ProjectRecord>>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let records = catalog.list_projects(owner, page::parse(query)?).await?;
    Ok(Json(records))
}

async fn delete_project(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
) -> Result<StatusCode, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    commit(async move {
        let chats = catalog.project_chat_ids(&owner, id).await?;
        let removal = prepare_workspace_removal(&auth, &owner, &chats).await?;
        let deleted = catalog.delete_project(owner, id).await;
        let cleanup = finish_workspace_removal(removal).await;
        deleted?;
        cleanup?;
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}

async fn add_project_file(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<ProjectFileInput>, JsonRejection>,
) -> Result<(StatusCode, Json<ProjectFileRecord>), ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let body = json_body(body)?;
    let name =
        valid_file_name(&body.name).ok_or(ApiError(StatusCode::BAD_REQUEST, INVALID_FILE_NAME))?;
    let content = validate_note_content(body.content)?;
    let record =
        commit(async move { catalog.add_project_file(owner, id, name, content).await }).await?;
    Ok((StatusCode::CREATED, Json(record)))
}

async fn list_project_files(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<Vec<ProjectFileRecord>>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let files = catalog.list_project_files(owner, id).await?;
    Ok(Json(files))
}

async fn delete_project_file(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    ids: Result<Path<(Uuid, Uuid)>, PathRejection>,
) -> Result<StatusCode, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let (project_id, file_id) = path_value(ids)?;
    commit(async move {
        catalog
            .delete_project_file(owner, project_id, file_id)
            .await
    })
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn create_chat(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    body: Result<Json<ChatInput>, JsonRejection>,
) -> Result<(StatusCode, Json<ChatRecord>), ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let body = json_body(body)?;
    let title = valid_title(&body.title).ok_or(ApiError(StatusCode::BAD_REQUEST, INVALID_TITLE))?;
    let project_id = body.project_id;
    let requested_id = body.id;
    let record = commit(async move {
        catalog
            .create_chat(owner, requested_id, project_id, title)
            .await
    })
    .await?;
    Ok((StatusCode::CREATED, Json(record)))
}

async fn list_chats(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    query: Result<Query<PageQuery>, QueryRejection>,
) -> Result<Json<Vec<ChatRecord>>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let records = catalog.list_chats(owner, page::parse(query)?).await?;
    Ok(Json(records))
}

async fn delete_chat(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
) -> Result<StatusCode, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    commit(async move {
        catalog.chat_exists(&owner, id).await?;
        let removal = prepare_workspace_removal(&auth, &owner, &[id]).await?;
        let deleted = catalog.delete_chat(owner, id).await;
        let cleanup = finish_workspace_removal(removal).await;
        deleted?;
        cleanup?;
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}

#[cfg(target_os = "linux")]
type WorkspaceRemoval = Vec<crate::hosted_runtime::WorkspaceLease>;

#[cfg(not(target_os = "linux"))]
type WorkspaceRemoval = ();

#[cfg(target_os = "linux")]
async fn prepare_workspace_removal(
    auth: &HostedAuth,
    owner: &str,
    chats: &[Uuid],
) -> Result<WorkspaceRemoval, ApiError> {
    for chat in chats {
        super::chat_turns::attempt_state::cancel_active_chat_attempts(owner, *chat).await?;
    }
    let mut leases = Vec::new();
    if let Some(runtime) = auth.runtime.as_ref() {
        for chat in chats {
            match runtime.acquire_workspace(*chat).await {
                Ok(Some(lease)) => leases.push(lease),
                Ok(None) => {}
                Err(error) => {
                    let _ = finish_workspace_removal(leases).await;
                    return Err(error);
                }
            }
        }
    }
    let mut failure = None;
    for lease in &leases {
        if let Err(error) = lease.clear_for_removal().await
            && failure.is_none()
        {
            failure = Some(error);
        }
    }
    if let Some(error) = failure {
        let _ = finish_workspace_removal(leases).await;
        return Err(error);
    }
    Ok(leases)
}

#[cfg(not(target_os = "linux"))]
async fn prepare_workspace_removal(
    _auth: &HostedAuth,
    _owner: &str,
    _chats: &[Uuid],
) -> Result<WorkspaceRemoval, ApiError> {
    Ok(())
}

#[cfg(target_os = "linux")]
async fn finish_workspace_removal(leases: WorkspaceRemoval) -> Result<(), ApiError> {
    let mut failure = None;
    for lease in leases {
        if let Err(error) = lease.finish_removal().await
            && failure.is_none()
        {
            failure = Some(error);
        }
    }
    match failure {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

#[cfg(not(target_os = "linux"))]
async fn finish_workspace_removal(_removal: WorkspaceRemoval) -> Result<(), ApiError> {
    Ok(())
}

#[cfg(target_os = "linux")]
fn validate_project_defaults(
    auth: &HostedAuth,
    harness: Option<&str>,
    model: Option<&str>,
) -> Result<(), ApiError> {
    let Some(runtime) = &auth.runtime else {
        return Ok(());
    };
    let host_default = runtime.target(None).ok().map(|(harness, _)| harness);
    let effective_harness = harness.or(host_default);
    if let Some(harness) = effective_harness {
        runtime
            .target(Some(harness))
            .map_err(|_| ApiError(StatusCode::CONFLICT, REQUESTED_HOSTED_TARGET_UNAVAILABLE))?;
    }
    if let Some(model) = model {
        let Some(harness) = effective_harness else {
            return Err(ApiError(
                StatusCode::CONFLICT,
                PROJECT_DEFAULT_MODEL_HAS_NO_HOSTED_TARGET,
            ));
        };
        let (_, target) = runtime
            .target(Some(harness))
            .map_err(|_| ApiError(StatusCode::CONFLICT, REQUESTED_HOSTED_TARGET_UNAVAILABLE))?;
        if !target.models.contains_key(model) {
            return Err(ApiError(
                StatusCode::CONFLICT,
                REQUESTED_MODEL_UNAVAILABLE_FOR_TARGET,
            ));
        }
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn validate_project_defaults(
    _auth: &HostedAuth,
    _harness: Option<&str>,
    _model: Option<&str>,
) -> Result<(), ApiError> {
    Ok(())
}

fn validate_instructions(instructions: String) -> Result<String, ApiError> {
    if instructions.len() > 3000
        || instructions
            .chars()
            .any(|ch| ch.is_control() && ch != '\n' && ch != '\t')
    {
        return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_INSTRUCTIONS));
    }
    Ok(instructions)
}

fn validate_note_content(content: String) -> Result<String, ApiError> {
    if content.trim().is_empty()
        || content.len() > 32 * 1024
        || content
            .chars()
            .any(|ch| ch.is_control() && ch != '\n' && ch != '\t' && ch != '\r')
    {
        return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_FILE_CONTENT));
    }
    Ok(content)
}
