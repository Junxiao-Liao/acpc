#[cfg(target_os = "linux")]
use acpc_protocol::events::SessionEvent;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Extension, Json, Path, State};
use axum::http::{HeaderMap, StatusCode};
use uuid::Uuid;

use crate::ApiError;
#[cfg(target_os = "linux")]
use crate::DetailedError;
use crate::cloud_catalog::records::{
    ChatEffortInput, ChatSwitchInput, valid_optional_identifier, valid_title,
};
use crate::cloud_catalog::store::CloudCatalog;
use crate::cloud_catalog::strings::{
    HOSTED_RUNTIME_UNAVAILABLE, INVALID_FILE_CONTENT, INVALID_INSTRUCTIONS,
};
#[cfg(target_os = "linux")]
use crate::cloud_catalog::strings::{
    HOSTED_TARGET_LAUNCH_OR_MODEL_VALIDATION_FAILED, INVALID_HARNESS, INVALID_MODEL,
    PROJECT_DEFAULT_MODEL_HAS_NO_HOSTED_TARGET, REQUESTED_HOSTED_TARGET_UNAVAILABLE,
    REQUESTED_MODEL_UNAVAILABLE_FOR_TARGET,
};
use crate::extract::{json_body, path_value};
use crate::hosted_auth::{self, HostedAuth};
use crate::mutation::commit;
#[cfg(target_os = "linux")]
use crate::strings::INVALID_THOUGHT_LEVEL;

#[cfg(target_os = "linux")]
pub(super) async fn cloud_targets(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
) -> Result<Json<crate::cloud_catalog::chat_turns::routing::TargetsResponse>, ApiError> {
    hosted_auth::authenticated_email(&auth, &headers).await?;
    let runtime = auth
        .runtime
        .clone()
        .ok_or(ApiError(StatusCode::NOT_FOUND, HOSTED_RUNTIME_UNAVAILABLE))?;
    let response =
        crate::cloud_catalog::chat_turns::routing::targets_response(&runtime, None, None)?;
    Ok(Json(response))
}

#[cfg(not(target_os = "linux"))]
pub(super) async fn cloud_targets() -> Result<Json<serde_json::Value>, ApiError> {
    Err(ApiError(StatusCode::NOT_FOUND, HOSTED_RUNTIME_UNAVAILABLE))
}

#[cfg(target_os = "linux")]
pub(super) async fn chat_targets(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<crate::cloud_catalog::chat_turns::routing::TargetsResponse>, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let id = path_value(id)?;
    let runtime = auth
        .runtime
        .clone()
        .ok_or(ApiError(StatusCode::NOT_FOUND, HOSTED_RUNTIME_UNAVAILABLE))?;
    let effective = match crate::cloud_catalog::chat_turns::routing::effective_target(
        &catalog, &runtime, &owner, id,
    )
    .await
    {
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
                    crate::cloud_catalog::chat_turns::routing::parse_effort_options(&encoded),
                    current,
                )
            }),
        None => None,
    };
    let response = crate::cloud_catalog::chat_turns::routing::targets_response(
        &runtime,
        effective.as_ref(),
        discovered,
    )?;
    Ok(Json(response))
}

#[cfg(not(target_os = "linux"))]
pub(super) async fn chat_targets() -> Result<Json<serde_json::Value>, ApiError> {
    Err(ApiError(StatusCode::NOT_FOUND, HOSTED_RUNTIME_UNAVAILABLE))
}

#[cfg(target_os = "linux")]
pub(super) async fn switch_chat(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    Extension(admission): Extension<crate::cloud_catalog::turn_admission::TurnAdmission>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<ChatSwitchInput>, JsonRejection>,
) -> Result<Json<Vec<SessionEvent>>, DetailedError> {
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
            return Err(
                ApiError(StatusCode::CONFLICT, REQUESTED_MODEL_UNAVAILABLE_FOR_TARGET).into(),
            );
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
            .map_err(|error| {
                DetailedError::because(
                    StatusCode::BAD_GATEWAY,
                    HOSTED_TARGET_LAUNCH_OR_MODEL_VALIDATION_FAILED,
                    error,
                )
            })?;
        crate::cloud_catalog::turn::capture_effort_options(
            &probe,
            Some((&catalog, harness.as_str())),
        )
        .await;
        let native_id = probe.native_id.clone();
        probe.shutdown().await;
        crate::cloud_catalog::chat_turns::routing::commit_switch(
            &catalog, &owner, id, &harness, &model, &native_id,
        )
        .await
        .map_err(DetailedError::from)
    })
    .await?;
    Ok(Json(Vec::new()))
}

#[cfg(not(target_os = "linux"))]
pub(super) async fn switch_chat(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<ChatSwitchInput>, JsonRejection>,
) -> Result<Json<Vec<SessionEvent>>, ApiError> {
    let _ = (auth, headers, path_value(id)?, json_body(body)?);
    Err(ApiError(StatusCode::NOT_FOUND, HOSTED_RUNTIME_UNAVAILABLE))
}

#[cfg(target_os = "linux")]
pub(super) async fn set_chat_effort(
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
pub(super) async fn set_chat_effort() -> Result<Json<serde_json::Value>, ApiError> {
    Err(ApiError(StatusCode::NOT_FOUND, HOSTED_RUNTIME_UNAVAILABLE))
}

#[cfg(target_os = "linux")]
pub(super) fn validate_project_defaults(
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
pub(super) fn validate_project_defaults(
    _auth: &HostedAuth,
    _harness: Option<&str>,
    _model: Option<&str>,
) -> Result<(), ApiError> {
    Ok(())
}

pub(super) fn validate_instructions(instructions: String) -> Result<String, ApiError> {
    if instructions.len() > 3000
        || instructions
            .chars()
            .any(|ch| ch.is_control() && ch != '\n' && ch != '\t')
    {
        return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_INSTRUCTIONS));
    }
    Ok(instructions)
}

pub(super) fn validate_note_content(content: String) -> Result<String, ApiError> {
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
