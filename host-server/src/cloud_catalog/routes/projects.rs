use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{Extension, Json, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use uuid::Uuid;

use crate::cloud_catalog::page::{self, PageQuery};
use crate::cloud_catalog::records::{
    ProjectFileEntry, ProjectFileInput, ProjectFileRecord, ProjectInput, ProjectRecord,
    ProjectUpdateInput, valid_file_content, valid_instructions, valid_name,
    valid_optional_identifier, valid_title,
};
use crate::cloud_catalog::store::CloudCatalog;
use crate::cloud_catalog::strings::{
    INVALID_DEFAULT_HARNESS, INVALID_DEFAULT_MODEL, INVALID_FILE_NAME, INVALID_TITLE,
};
use crate::extract::{json_body, path_value};
use crate::hosted_auth::{self, HostedAuth};
use crate::mutation::commit;
use crate::{ApiError, DetailedError};

use super::chats::{finish_workspace_removal, prepare_workspace_removal};
use super::controls::validate_project_defaults;

pub(super) async fn create_project(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    body: Result<Json<ProjectInput>, JsonRejection>,
) -> Result<(StatusCode, Json<ProjectRecord>), ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let body = json_body(body)?;
    let title = valid_title(&body.title).ok_or(ApiError(StatusCode::BAD_REQUEST, INVALID_TITLE))?;
    let instructions = valid_instructions(body.instructions.unwrap_or_default())?;
    let default_harness = valid_optional_identifier(body.default_harness)
        .ok_or(ApiError(StatusCode::BAD_REQUEST, INVALID_DEFAULT_HARNESS))?;
    let default_model = valid_optional_identifier(body.default_model)
        .ok_or(ApiError(StatusCode::BAD_REQUEST, INVALID_DEFAULT_MODEL))?;
    validate_project_defaults(
        &auth,
        &owner,
        default_harness.as_deref(),
        default_model.as_deref(),
    )?;
    let record = commit(async move {
        catalog
            .create_project(owner, title, instructions, default_harness, default_model)
            .await
    })
    .await?;
    Ok((StatusCode::CREATED, Json(record)))
}

pub(super) async fn update_project(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<ProjectUpdateInput>, JsonRejection>,
) -> Result<Json<ProjectRecord>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let body = json_body(body)?;
    let instructions = body.instructions.map(valid_instructions).transpose()?;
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
    validate_project_defaults(
        &auth,
        &owner,
        merged_harness.as_deref(),
        merged_model.as_deref(),
    )?;
    let record = commit(async move {
        catalog
            .update_project(owner, id, instructions, default_harness, default_model)
            .await
    })
    .await?;
    Ok(Json(record))
}

pub(super) async fn list_projects(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    query: Result<Query<PageQuery>, QueryRejection>,
) -> Result<Json<Vec<ProjectRecord>>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let records = catalog.list_projects(owner, page::parse(query)?).await?;
    Ok(Json(records))
}

pub(super) async fn delete_project(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
) -> Result<StatusCode, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    commit(async move {
        let chats = catalog.project_chat_ids(&owner, id).await?;
        let removal = prepare_workspace_removal(&auth, &catalog, &owner, &chats).await?;
        let deleted = catalog.delete_project(owner, id).await;
        let cleanup = finish_workspace_removal(removal).await;
        deleted?;
        cleanup?;
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}

#[cfg(target_os = "linux")]
async fn require_room(auth: &HostedAuth, owner: &str, bytes: usize) -> Result<(), DetailedError> {
    auth.space.require_room_for_file(owner, bytes).await
}

#[cfg(not(target_os = "linux"))]
async fn require_room(_: &HostedAuth, _: &str, _: usize) -> Result<(), DetailedError> {
    Ok(())
}

pub(super) async fn add_project_file(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<ProjectFileInput>, JsonRejection>,
) -> Result<(StatusCode, Json<ProjectFileRecord>), DetailedError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let body = json_body(body)?;
    let name =
        valid_name(&body.name).ok_or(ApiError(StatusCode::BAD_REQUEST, INVALID_FILE_NAME))?;
    let content = valid_file_content(body.content)?;
    require_room(&auth, &owner, content.len()).await?;
    let record =
        commit(async move { catalog.add_project_file(owner, id, name, content).await }).await?;
    Ok((StatusCode::CREATED, Json(record)))
}

pub(super) async fn list_project_files(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<Vec<ProjectFileEntry>>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let files = catalog.list_project_files(owner, id).await?;
    Ok(Json(files))
}

pub(super) async fn project_file(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    ids: Result<Path<(Uuid, Uuid)>, PathRejection>,
) -> Result<Json<ProjectFileRecord>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let (project_id, file_id) = path_value(ids)?;
    let file = catalog.project_file(owner, project_id, file_id).await?;
    Ok(Json(file))
}

pub(super) async fn delete_project_file(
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
