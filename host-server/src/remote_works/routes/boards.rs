use acpc_protocol::remote_work::BridgeServerMessage;
use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use serde_json::Value;
use uuid::Uuid;

use crate::DetailedError;
use crate::extract::{json_body, path_value, query_value};
use crate::hosted_auth::{self, HostedAuth};
use crate::local_routes::boards::{BoardPostBody, BoardPostsQuery};

pub(super) async fn list(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<Value>, DetailedError> {
    let owner = hosted_auth::authenticated_name(&auth, &headers).await?;
    let command = BridgeServerMessage::ListBoards {
        request_id: Uuid::new_v4(),
    };
    let id = path_value(id)?;
    let boards = auth.remote_works.dispatch(&owner, id, command).await?;
    Ok(Json(boards))
}

pub(super) async fn read(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    path: Result<Path<(Uuid, String)>, PathRejection>,
    query: Result<Query<BoardPostsQuery>, QueryRejection>,
) -> Result<Json<Value>, DetailedError> {
    let owner = hosted_auth::authenticated_name(&auth, &headers).await?;
    let (id, board) = path_value(path)?;
    let command = BridgeServerMessage::ReadBoard {
        request_id: Uuid::new_v4(),
        board,
        after: query_value(query)?.after,
    };
    let posts = auth.remote_works.dispatch(&owner, id, command).await?;
    Ok(Json(posts))
}

pub(super) async fn post(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    path: Result<Path<(Uuid, String)>, PathRejection>,
    body: Result<Json<BoardPostBody>, JsonRejection>,
) -> Result<(StatusCode, Json<Value>), DetailedError> {
    let owner = hosted_auth::authenticated_name(&auth, &headers).await?;
    let (id, board) = path_value(path)?;
    let BoardPostBody { text, to } = json_body(body)?;
    let command = BridgeServerMessage::PostToBoard {
        request_id: Uuid::new_v4(),
        board,
        text,
        to,
    };
    let posted = auth.remote_works.dispatch(&owner, id, command).await?;
    Ok((StatusCode::CREATED, Json(posted)))
}
