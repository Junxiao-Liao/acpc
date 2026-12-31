use acpc_protocol::orchestration::{Board, BoardPosts, PostedToBoard};
use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use uuid::Uuid;

use crate::extract::{json_body, path_value, query_value};
use crate::local_routes::sessions::live_session;
use crate::mutation::commit;
use crate::strings::{BOARDS_UNAVAILABLE, POST_NOT_ACCEPTED, UNKNOWN_BOARD, UNKNOWN_SESSION};
use crate::{ApiError, DetailedError, HostState};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BoardPostsQuery {
    #[serde(default)]
    pub after: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BoardPostBody {
    pub text: String,
    #[serde(default)]
    pub to: Vec<String>,
}

fn unavailable(error: anyhow::Error) -> DetailedError {
    DetailedError::because(StatusCode::INTERNAL_SERVER_ERROR, BOARDS_UNAVAILABLE, error)
}

pub(crate) async fn list(
    State(state): State<HostState>,
    id: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<Vec<Board>>, DetailedError> {
    let id = path_value(id)?;
    if !state.store.exists(id).await.map_err(unavailable)? {
        return Err(ApiError(StatusCode::NOT_FOUND, UNKNOWN_SESSION).into());
    }
    let boards = state.store.boards(id).await.map_err(unavailable)?;
    Ok(Json(boards))
}

pub(crate) async fn read(
    State(state): State<HostState>,
    path: Result<Path<(Uuid, String)>, PathRejection>,
    query: Result<Query<BoardPostsQuery>, QueryRejection>,
) -> Result<Json<BoardPosts>, DetailedError> {
    let (id, board) = path_value(path)?;
    let after = query_value(query)?.after;
    let read = state.store.read_board(id, &board, after).await;
    let posts = read
        .map_err(unavailable)?
        .ok_or(ApiError(StatusCode::NOT_FOUND, UNKNOWN_BOARD))?;
    Ok(Json(posts))
}

pub(crate) async fn post(
    State(state): State<HostState>,
    path: Result<Path<(Uuid, String)>, PathRejection>,
    body: Result<Json<BoardPostBody>, JsonRejection>,
) -> Result<(StatusCode, Json<PostedToBoard>), DetailedError> {
    let (id, board) = path_value(path)?;
    let BoardPostBody { text, to } = json_body(body)?;
    commit(async move {
        let session = live_session(&state, id).await?;
        let posted = session
            .post_to_board(&board, text, to)
            .await
            .map_err(|error| {
                DetailedError::because(StatusCode::CONFLICT, POST_NOT_ACCEPTED, error)
            })?;
        Ok((StatusCode::CREATED, Json(posted)))
    })
    .await
}
