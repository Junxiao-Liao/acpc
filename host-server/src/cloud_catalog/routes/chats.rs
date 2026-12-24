use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{Extension, Json, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use uuid::Uuid;

use crate::ApiError;
use crate::cloud_catalog::page::{self, PageQuery};
use crate::cloud_catalog::records::{ChatInput, ChatRecord, valid_title};
use crate::cloud_catalog::store::CloudCatalog;
use crate::cloud_catalog::strings::INVALID_TITLE;
use crate::extract::{json_body, path_value};
use crate::hosted_auth::{self, HostedAuth};
use crate::mutation::commit;

#[cfg(target_os = "linux")]
type WorkspaceRemoval = Vec<crate::hosted_runtime::WorkspaceLease>;
#[cfg(not(target_os = "linux"))]
type WorkspaceRemoval = ();

pub(super) async fn create_chat(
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

pub(super) async fn list_chats(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    query: Result<Query<PageQuery>, QueryRejection>,
) -> Result<Json<Vec<ChatRecord>>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let records = catalog.list_chats(owner, page::parse(query)?).await?;
    Ok(Json(records))
}

pub(super) async fn delete_chat(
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
pub(super) async fn prepare_workspace_removal(
    auth: &HostedAuth,
    owner: &str,
    chats: &[Uuid],
) -> Result<WorkspaceRemoval, ApiError> {
    for chat in chats {
        crate::cloud_catalog::chat_turns::attempt_state::cancel_active_chat_attempts(owner, *chat)
            .await?;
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
pub(super) async fn prepare_workspace_removal(
    _auth: &HostedAuth,
    _owner: &str,
    _chats: &[Uuid],
) -> Result<WorkspaceRemoval, ApiError> {
    Ok(())
}

#[cfg(target_os = "linux")]
pub(super) async fn finish_workspace_removal(leases: WorkspaceRemoval) -> Result<(), ApiError> {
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
pub(super) async fn finish_workspace_removal(_removal: WorkspaceRemoval) -> Result<(), ApiError> {
    Ok(())
}
