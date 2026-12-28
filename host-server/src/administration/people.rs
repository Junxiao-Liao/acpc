use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Json, Path, State};
use axum::http::StatusCode;
use rust_i18n::t;
use serde::{Deserialize, Serialize};

use super::strings::{
    ACCOUNT_EXISTS, ADMIN_CANNOT_BE_REMOVED, LOG_ACCOUNT_ADDED, LOG_ACCOUNT_REMOVED,
    NOT_AN_ACCOUNT_NAME, UNKNOWN_ACCOUNT,
};
use crate::extract::{json_body, path_value};
use crate::hosted_auth::{HostedAuth, normalize_name};
use crate::mutation::commit;
use crate::{ApiError, server_log};

#[derive(Serialize)]
pub(super) struct Person {
    name: String,
    admin: bool,
    added_at: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NewPerson {
    name: String,
    password: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NewPassword {
    password: String,
}

fn everybody(auth: &HostedAuth) -> Json<Vec<Person>> {
    let people = auth.people.everybody().into_iter();
    let people = people.map(|(name, added_at)| Person {
        admin: auth.people.is_admin(&name),
        name,
        added_at,
    });
    Json(people.collect())
}

fn known_name(
    auth: &HostedAuth,
    name: Result<Path<String>, PathRejection>,
) -> Result<String, ApiError> {
    normalize_name(&path_value(name)?)
        .filter(|name| auth.people.account(name).is_some())
        .ok_or(ApiError(StatusCode::NOT_FOUND, UNKNOWN_ACCOUNT))
}

pub(super) async fn list(State(auth): State<HostedAuth>) -> Json<Vec<Person>> {
    everybody(&auth)
}

pub(super) async fn add(
    State(auth): State<HostedAuth>,
    body: Result<Json<NewPerson>, JsonRejection>,
) -> Result<Json<Vec<Person>>, ApiError> {
    let body = json_body(body)?;
    let name =
        normalize_name(&body.name).ok_or(ApiError(StatusCode::BAD_REQUEST, NOT_AN_ACCOUNT_NAME))?;
    if auth.people.account(&name).is_some() {
        return Err(ApiError(StatusCode::CONFLICT, ACCOUNT_EXISTS));
    }
    commit(async move {
        auth.set_password(&name, body.password).await?;
        server_log::write_event(&t!(LOG_ACCOUNT_ADDED, name = name));
        Ok(everybody(&auth))
    })
    .await
}

pub(super) async fn set_password(
    State(auth): State<HostedAuth>,
    name: Result<Path<String>, PathRejection>,
    body: Result<Json<NewPassword>, JsonRejection>,
) -> Result<StatusCode, ApiError> {
    let name = known_name(&auth, name)?;
    let password = json_body(body)?.password;
    commit(async move {
        auth.set_password(&name, password).await?;
        auth.end_secret_chats_of(name);
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}

pub(super) async fn remove(
    State(auth): State<HostedAuth>,
    name: Result<Path<String>, PathRejection>,
) -> Result<Json<Vec<Person>>, ApiError> {
    let name = known_name(&auth, name)?;
    if auth.people.is_admin(&name) {
        return Err(ApiError(StatusCode::CONFLICT, ADMIN_CANNOT_BE_REMOVED));
    }
    commit(async move {
        auth.catalog.server_records()?.remove_account(&name).await?;
        auth.people.remove(&name);
        auth.end_everything_of(&name).await;
        auth.forget_harness_settings_of(&name).await?;
        server_log::write_event(&t!(LOG_ACCOUNT_REMOVED, name = name));
        Ok(everybody(&auth))
    })
    .await
}
