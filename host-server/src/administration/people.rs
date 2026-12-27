use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Json, Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};

use super::strings::{ADMIN_CANNOT_BE_REMOVED, NOT_AN_EMAIL_ADDRESS};
use crate::ApiError;
use crate::extract::{json_body, path_value};
use crate::hosted_auth::{HostedAuth, normalize_email};
use crate::mutation::commit;

#[derive(Serialize)]
pub(super) struct Person {
    email: String,
    admin: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    added_at: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NewPerson {
    email: String,
}

fn everybody(auth: &HostedAuth) -> Json<Vec<Person>> {
    let admin = auth.people.admin().map(|email| Person {
        email: email.to_owned(),
        admin: true,
        added_at: None,
    });
    let others = auth.people.everybody_else().into_iter();
    let others = others.map(|(email, added_at)| Person {
        email,
        admin: false,
        added_at: Some(added_at).filter(|time| *time > 0),
    });
    Json(admin.into_iter().chain(others).collect())
}

pub(super) async fn list(State(auth): State<HostedAuth>) -> Json<Vec<Person>> {
    everybody(&auth)
}

pub(super) async fn add(
    State(auth): State<HostedAuth>,
    body: Result<Json<NewPerson>, JsonRejection>,
) -> Result<Json<Vec<Person>>, ApiError> {
    let email = normalize_email(&json_body(body)?.email)
        .ok_or(ApiError(StatusCode::BAD_REQUEST, NOT_AN_EMAIL_ADDRESS))?;
    commit(async move {
        let now = jsonwebtoken::get_current_timestamp();
        auth.catalog
            .server_records()?
            .add_person(&email, now)
            .await?;
        auth.people.add(email, now);
        Ok(everybody(&auth))
    })
    .await
}

pub(super) async fn remove(
    State(auth): State<HostedAuth>,
    email: Result<Path<String>, PathRejection>,
) -> Result<Json<Vec<Person>>, ApiError> {
    let email = normalize_email(&path_value(email)?)
        .ok_or(ApiError(StatusCode::BAD_REQUEST, NOT_AN_EMAIL_ADDRESS))?;
    if auth.people.is_admin(&email) {
        return Err(ApiError(StatusCode::CONFLICT, ADMIN_CANNOT_BE_REMOVED));
    }
    commit(async move {
        auth.catalog.server_records()?.remove_person(&email).await?;
        auth.people.remove(&email);
        auth.end_everything_of(&email).await;
        auth.forget_harness_settings_of(&email).await?;
        Ok(everybody(&auth))
    })
    .await
}
