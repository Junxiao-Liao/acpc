use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Json, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post, put};
use axum::{Extension, Router};
use serde::Deserialize;

use super::added_services::{own_provider_routes, web_service_routes};
use super::strings::{HARNESS_UNKNOWN, KEY_REFUSED, NOT_A_KEY, NOT_RULES, PROVIDER_UNKNOWN};
use super::view::{HarnessSettings, settings_of};
use super::work::Job;
use super::{EVERYBODY, Harnesses, key_check, sign_in_routes};
use crate::ApiError;
use crate::extract::{json_body, path_value};
use crate::hosted_auth::{HostedAuth, authenticated_name};
use crate::mutation::commit;

const LONGEST_KEY: usize = 512;
const LONGEST_RULE: usize = 200;
const MOST_RULES: usize = 200;

pub(super) type Settings = Result<Json<HarnessSettings>, ApiError>;

#[derive(Clone, Copy)]
pub(crate) enum Scope {
    Mine,
    Everybody,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewKey {
    key: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewRules {
    rules: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewSwitch {
    is_on: bool,
}

pub(crate) fn router(scope: Scope) -> Router<HostedAuth> {
    let routes = Router::new()
        .route("/", get(show))
        .route("/keys/{provider}", put(save_key).delete(forget_key))
        .route("/{harness}/rules", put(save_rules))
        .merge(sign_in_routes::routes())
        .merge(own_provider_routes());
    match scope {
        Scope::Mine => routes,
        Scope::Everybody => routes
            .route("/{harness}/switch", put(switch))
            .route("/{harness}/update", post(update))
            .merge(web_service_routes()),
    }
    .layer(Extension(scope))
}

pub(super) async fn owner_and_harnesses(
    auth: &HostedAuth,
    headers: &HeaderMap,
    scope: Scope,
) -> Result<(String, Harnesses), ApiError> {
    let person = authenticated_name(auth, headers).await?;
    let owner = match scope {
        Scope::Mine => person,
        Scope::Everybody => EVERYBODY.to_owned(),
    };
    let runtime = auth
        .runtime
        .as_ref()
        .ok_or_else(crate::cloud_catalog::unavailable)?;
    Ok((owner, runtime.harnesses().clone()))
}

fn known_harness(harnesses: &Harnesses, name: &str) -> Result<(), ApiError> {
    harnesses
        .list()
        .harnesses
        .contains_key(name)
        .then_some(())
        .ok_or(ApiError(StatusCode::NOT_FOUND, HARNESS_UNKNOWN))
}

pub(super) fn clean_key(typed: &str) -> Result<String, ApiError> {
    let key = typed.trim();
    let is_key = !key.is_empty()
        && key.len() <= LONGEST_KEY
        && key.bytes().all(|byte| byte.is_ascii_graphic());
    is_key
        .then(|| key.to_owned())
        .ok_or(ApiError(StatusCode::BAD_REQUEST, NOT_A_KEY))
}

async fn show(
    State(auth): State<HostedAuth>,
    Extension(scope): Extension<Scope>,
    headers: HeaderMap,
) -> Settings {
    let (owner, harnesses) = owner_and_harnesses(&auth, &headers, scope).await?;
    Ok(Json(settings_of(&harnesses, &owner)))
}

async fn save_key(
    State(auth): State<HostedAuth>,
    Extension(scope): Extension<Scope>,
    headers: HeaderMap,
    provider: Result<Path<String>, PathRejection>,
    body: Result<Json<NewKey>, JsonRejection>,
) -> Settings {
    let (owner, harnesses) = owner_and_harnesses(&auth, &headers, scope).await?;
    let provider = path_value(provider)?;
    let key = clean_key(&json_body(body)?.key)?;
    let known = harnesses
        .provider(&provider)
        .ok_or(ApiError(StatusCode::NOT_FOUND, PROVIDER_UNKNOWN))?;
    if let Some(check) = &known.check
        && key_check::is_refused(check, &key).await
    {
        return Err(ApiError(StatusCode::UNPROCESSABLE_ENTITY, KEY_REFUSED));
    }
    commit(async move {
        harnesses.save_key(&owner, &provider, key).await?;
        Ok(Json(settings_of(&harnesses, &owner)))
    })
    .await
}

async fn forget_key(
    State(auth): State<HostedAuth>,
    Extension(scope): Extension<Scope>,
    headers: HeaderMap,
    provider: Result<Path<String>, PathRejection>,
) -> Settings {
    let (owner, harnesses) = owner_and_harnesses(&auth, &headers, scope).await?;
    let provider = path_value(provider)?;
    commit(async move {
        harnesses.forget_key(&owner, &provider).await?;
        Ok(Json(settings_of(&harnesses, &owner)))
    })
    .await
}

async fn save_rules(
    State(auth): State<HostedAuth>,
    Extension(scope): Extension<Scope>,
    headers: HeaderMap,
    harness: Result<Path<String>, PathRejection>,
    body: Result<Json<NewRules>, JsonRejection>,
) -> Settings {
    let (owner, harnesses) = owner_and_harnesses(&auth, &headers, scope).await?;
    let harness = path_value(harness)?;
    known_harness(&harnesses, &harness)?;
    let rules: Vec<String> = json_body(body)?
        .rules
        .iter()
        .map(|rule| rule.trim().to_owned())
        .filter(|rule| !rule.is_empty())
        .collect();
    if rules.len() > MOST_RULES || rules.iter().any(|rule| rule.len() > LONGEST_RULE) {
        return Err(ApiError(StatusCode::BAD_REQUEST, NOT_RULES));
    }
    commit(async move {
        harnesses.save_rules(&owner, &harness, rules).await?;
        Ok(Json(settings_of(&harnesses, &owner)))
    })
    .await
}

async fn switch(
    State(auth): State<HostedAuth>,
    Extension(scope): Extension<Scope>,
    headers: HeaderMap,
    harness: Result<Path<String>, PathRejection>,
    body: Result<Json<NewSwitch>, JsonRejection>,
) -> Settings {
    let (owner, harnesses) = owner_and_harnesses(&auth, &headers, scope).await?;
    let harness = path_value(harness)?;
    known_harness(&harnesses, &harness)?;
    let is_on = json_body(body)?.is_on;
    commit(async move {
        harnesses.switch(&harness, is_on).await?;
        Ok(Json(settings_of(&harnesses, &owner)))
    })
    .await
}

async fn update(
    State(auth): State<HostedAuth>,
    Extension(scope): Extension<Scope>,
    headers: HeaderMap,
    harness: Result<Path<String>, PathRejection>,
) -> Settings {
    let (owner, harnesses) = owner_and_harnesses(&auth, &headers, scope).await?;
    let harness = path_value(harness)?;
    known_harness(&harnesses, &harness)?;
    harnesses.ask_for(Job::Update(harness));
    Ok(Json(settings_of(&harnesses, &owner)))
}
