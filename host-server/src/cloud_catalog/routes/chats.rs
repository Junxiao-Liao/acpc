use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{Extension, Json, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
#[cfg(target_os = "linux")]
use futures_util::future::join_all;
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
pub(super) struct WorkspaceRemoval {
    leases: Vec<crate::hosted_runtime::WorkspaceLease>,
    _closed: Vec<crate::cloud_catalog::chat_turns::live_turns::ClosedChat>,
}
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
        let removal = prepare_workspace_removal(&auth, &catalog, &owner, &[id]).await?;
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
    catalog: &CloudCatalog,
    owner: &str,
    chats: &[Uuid],
) -> Result<WorkspaceRemoval, ApiError> {
    let closed = join_all(
        chats
            .iter()
            .map(|chat| catalog.live_turns.close(owner, *chat)),
    )
    .await;
    let mut removal = WorkspaceRemoval {
        leases: Vec::new(),
        _closed: closed,
    };
    if let Some(runtime) = auth.runtime.as_ref() {
        for chat in chats {
            match runtime.acquire_workspace(*chat).await {
                Ok(lease) => removal.leases.extend(lease),
                Err(error) => {
                    let _ = finish_workspace_removal(removal).await;
                    return Err(error);
                }
            }
        }
    }
    let mut failure = None;
    for lease in &removal.leases {
        if let Err(error) = lease.clear_for_removal().await
            && failure.is_none()
        {
            failure = Some(error);
        }
    }
    if let Some(error) = failure {
        let _ = finish_workspace_removal(removal).await;
        return Err(error);
    }
    Ok(removal)
}

#[cfg(not(target_os = "linux"))]
pub(super) async fn prepare_workspace_removal(
    _auth: &HostedAuth,
    _catalog: &CloudCatalog,
    _owner: &str,
    _chats: &[Uuid],
) -> Result<WorkspaceRemoval, ApiError> {
    Ok(())
}

#[cfg(target_os = "linux")]
pub(super) async fn finish_workspace_removal(removal: WorkspaceRemoval) -> Result<(), ApiError> {
    let mut failure = None;
    for lease in removal.leases {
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
