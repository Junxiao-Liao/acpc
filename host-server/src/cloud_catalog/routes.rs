use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, Json, State};
use axum::http::{HeaderMap, StatusCode};
use axum::{Router, routing};

use super::records::{ChatInput, ChatRecord, ProjectInput, ProjectRecord, valid_title};
use super::store::CloudCatalog;
use crate::ApiError;
use crate::extract::json_body;
use crate::hosted_auth::{self, HostedAuth};
use crate::mutation::commit;

pub(super) fn catalog_router(catalog: CloudCatalog) -> Router<HostedAuth> {
    Router::new()
        .route(
            "/api/cloud/projects",
            routing::post(create_project).get(list_projects),
        )
        .route(
            "/api/cloud/chats",
            routing::post(create_chat).get(list_chats),
        )
        .layer(Extension(catalog))
}

async fn create_project(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    body: Result<Json<ProjectInput>, JsonRejection>,
) -> Result<(StatusCode, Json<ProjectRecord>), ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let body = json_body(body)?;
    let title =
        valid_title(&body.title).ok_or(ApiError(StatusCode::BAD_REQUEST, "invalid title"))?;
    let instructions = body.instructions.unwrap_or_default();
    if instructions.len() > 3000
        || instructions
            .chars()
            .any(|ch| ch.is_control() && ch != '\n' && ch != '\t')
    {
        return Err(ApiError(StatusCode::BAD_REQUEST, "invalid instructions"));
    }
    let record =
        commit(async move { catalog.create_project(owner, title, instructions).await }).await?;
    Ok((StatusCode::CREATED, Json(record)))
}

async fn list_projects(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
) -> Result<Json<Vec<ProjectRecord>>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let records = catalog.list_projects(owner).await?;
    Ok(Json(records))
}

async fn create_chat(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    body: Result<Json<ChatInput>, JsonRejection>,
) -> Result<(StatusCode, Json<ChatRecord>), ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let body = json_body(body)?;
    let title =
        valid_title(&body.title).ok_or(ApiError(StatusCode::BAD_REQUEST, "invalid title"))?;
    let project_id = body.project_id;
    let record = commit(async move { catalog.create_chat(owner, project_id, title).await }).await?;
    Ok((StatusCode::CREATED, Json(record)))
}

async fn list_chats(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
) -> Result<Json<Vec<ChatRecord>>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let records = catalog.list_chats(owner).await?;
    Ok(Json(records))
}
