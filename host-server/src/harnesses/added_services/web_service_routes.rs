use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Json, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::put;
use axum::{Extension, Router};
use serde::Deserialize;

use super::own_providers::clean_address;
use super::web_services::AddedWebService;
use crate::ApiError;
use crate::extract::{json_body, path_value};
use crate::harnesses::accepted_keys::AnnouncedCheck;
use crate::harnesses::key_check;
use crate::harnesses::routes::{Scope, Settings, clean_key, owner_and_harnesses};
use crate::harnesses::state::{EVERYBODY, at};
use crate::harnesses::strings::{KEY_REFUSED, NOT_A_KEY, NOT_AN_ADDRESS, WEB_SERVICE_UNKNOWN};
use crate::harnesses::view::settings_of;
use crate::hosted_auth::HostedAuth;
use crate::mutation::commit;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TypedWebService {
    address: Option<String>,
    key: Option<String>,
}

pub(in crate::harnesses) fn routes() -> Router<HostedAuth> {
    Router::new().route("/web-services/{service}", put(add).delete(remove))
}

async fn add(
    State(auth): State<HostedAuth>,
    Extension(scope): Extension<Scope>,
    headers: HeaderMap,
    service: Result<Path<String>, PathRejection>,
    body: Result<Json<TypedWebService>, JsonRejection>,
) -> Settings {
    let (owner, harnesses) = owner_and_harnesses(&auth, &headers, scope).await?;
    let service = path_value(service)?;
    let typed = json_body(body)?;
    let (search, has_key) = {
        let state = harnesses.state();
        let search = state.web_services().remove(service.as_str()).cloned();
        let has_key = state.keys.contains_key(&at(EVERYBODY, &service));
        (search, has_key)
    };
    let search = search.ok_or(ApiError(StatusCode::NOT_FOUND, WEB_SERVICE_UNKNOWN))?;
    let address = match (search.needs_address(), typed.address) {
        (false, _) => None,
        (true, address) => Some(
            address
                .and_then(|address| clean_address(&address, true))
                .ok_or(ApiError(StatusCode::BAD_REQUEST, NOT_AN_ADDRESS))?,
        ),
    };
    let key = typed.key.filter(|_| search.needs_key());
    let key = key.map(|key| clean_key(&key)).transpose()?;
    if search.needs_key() && key.is_none() && !has_key {
        return Err(ApiError(StatusCode::BAD_REQUEST, NOT_A_KEY));
    }
    if let Some(key) = &key
        && let Some(check) = search
            .key_check
            .as_ref()
            .and_then(AnnouncedCheck::key_check)
        && key_check::is_refused(&check, key).await
    {
        return Err(ApiError(StatusCode::UNPROCESSABLE_ENTITY, KEY_REFUSED));
    }
    let added = AddedWebService {
        service: search.id,
        address,
    };
    commit(async move {
        harnesses.add_web_service(added, key).await?;
        Ok(Json(settings_of(&harnesses, &owner)))
    })
    .await
}

async fn remove(
    State(auth): State<HostedAuth>,
    Extension(scope): Extension<Scope>,
    headers: HeaderMap,
    service: Result<Path<String>, PathRejection>,
) -> Settings {
    let (owner, harnesses) = owner_and_harnesses(&auth, &headers, scope).await?;
    let service = path_value(service)?;
    if !harnesses.state().added_web_services.contains_key(&service) {
        return Err(ApiError(StatusCode::NOT_FOUND, WEB_SERVICE_UNKNOWN));
    }
    commit(async move {
        harnesses.forget_web_service(&service).await?;
        Ok(Json(settings_of(&harnesses, &owner)))
    })
    .await
}
