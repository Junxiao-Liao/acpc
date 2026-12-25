use acpc_protocol::remote_work::BridgeServerMessage;
use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use crate::extract::{json_body, path_value};
use crate::hosted_auth::{self, HostedAuth};
use crate::remote_works::strings::REMOTE_PEER_NO_MODE_CONTROL;
use crate::strings::{INVALID_MODE_ID, INVALID_THOUGHT_LEVEL};
use crate::{ApiError, DetailedError};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ModelBody {
    model_id: String,
    tier: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EffortBody {
    thought_level: String,
    tier: Option<String>,
}

pub(super) async fn set_model(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<ModelBody>, JsonRejection>,
) -> Result<Json<Value>, DetailedError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let body = json_body(body)?;
    let reply = auth
        .remote_works
        .dispatch(
            &owner,
            id,
            BridgeServerMessage::SetModel {
                request_id: Uuid::new_v4(),
                model_id: body.model_id,
                tier: body.tier,
            },
        )
        .await?;
    Ok(Json(reply))
}

pub(super) async fn set_effort(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<EffortBody>, JsonRejection>,
) -> Result<Json<Value>, DetailedError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let body = json_body(body)?;
    let thought_level = body.thought_level.trim().to_owned();
    if thought_level.is_empty() {
        return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_THOUGHT_LEVEL).into());
    }
    let reply = auth
        .remote_works
        .dispatch(
            &owner,
            id,
            BridgeServerMessage::SetThoughtLevel {
                request_id: Uuid::new_v4(),
                thought_level,
                tier: body.tier,
            },
        )
        .await?;
    Ok(Json(reply))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ModeBody {
    mode_id: String,
}

pub(super) async fn set_mode(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<ModeBody>, JsonRejection>,
) -> Result<Json<Value>, DetailedError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let body = json_body(body)?;
    let mode_id = body.mode_id.trim().to_owned();
    if mode_id.is_empty() {
        return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_MODE_ID).into());
    }
    let summary = auth.remote_works.summary(&owner, id).await?;
    let hosted = summary.origin == acpc_protocol::remote_work::RemoteWorkOrigin::Hosted;
    if !hosted
        && !summary
            .bridge_capabilities
            .iter()
            .any(|cap| cap == "set_mode")
    {
        return Err(ApiError(StatusCode::NOT_IMPLEMENTED, REMOTE_PEER_NO_MODE_CONTROL).into());
    }
    let reply = auth
        .remote_works
        .dispatch(
            &owner,
            id,
            BridgeServerMessage::SetMode {
                request_id: Uuid::new_v4(),
                mode_id,
            },
        )
        .await?;
    Ok(Json(reply))
}
