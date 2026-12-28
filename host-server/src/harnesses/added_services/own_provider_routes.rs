use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Json, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{post, put};
use axum::{Extension, Router};
use serde::Deserialize;

use super::own_providers::{OwnProvider, clean_address, clean_name};
use crate::ApiError;
use crate::extract::{json_body, path_value};
use crate::harnesses::Harnesses;
use crate::harnesses::routes::{Scope, Settings, clean_key, owner_and_harnesses};
use crate::harnesses::state::{EVERYBODY, at};
use crate::harnesses::strings::{
    ADDRESS_NOT_SECURE, NOT_A_FORMAT, NOT_A_NAME, NOT_AN_ADDRESS, PROVIDER_UNKNOWN,
    TOO_MANY_PROVIDERS,
};
use crate::harnesses::view::settings_of;
use crate::hosted_auth::HostedAuth;
use crate::mutation::commit;

const MOST_PROVIDERS: usize = 20;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TypedProvider {
    name: String,
    address: String,
    format: String,
    key: Option<String>,
}

pub(in crate::harnesses) fn routes() -> Router<HostedAuth> {
    Router::new()
        .route("/providers", post(add))
        .route("/providers/{provider}", put(change).delete(remove))
}

impl TypedProvider {
    fn read(
        self,
        harnesses: &Harnesses,
        owner: &str,
        known: Option<&OwnProvider>,
    ) -> Result<(OwnProvider, Option<String>), ApiError> {
        let refused = |reason| ApiError(StatusCode::BAD_REQUEST, reason);
        let is_shared = owner == EVERYBODY;
        let name = clean_name(&self.name).ok_or_else(|| refused(NOT_A_NAME))?;
        let address = clean_address(&self.address, is_shared).ok_or_else(|| {
            refused(if is_shared {
                NOT_AN_ADDRESS
            } else {
                ADDRESS_NOT_SECURE
            })
        })?;
        if !harnesses.formats_of_providers().contains(&self.format) {
            return Err(refused(NOT_A_FORMAT));
        }
        let key = self
            .key
            .filter(|key| !key.trim().is_empty())
            .map(|key| clean_key(&key))
            .transpose()?;
        let id = known.map_or_else(
            || harnesses.new_provider_id(owner, &name),
            |known| known.id.clone(),
        );
        let provider = OwnProvider {
            owner: owner.to_owned(),
            id,
            name,
            address,
            format: self.format,
        };
        Ok((provider, key))
    }
}

async fn add(
    State(auth): State<HostedAuth>,
    Extension(scope): Extension<Scope>,
    headers: HeaderMap,
    body: Result<Json<TypedProvider>, JsonRejection>,
) -> Settings {
    let (owner, harnesses) = owner_and_harnesses(&auth, &headers, scope).await?;
    let (provider, key) = json_body(body)?.read(&harnesses, &owner, None)?;
    if harnesses.state().own_providers_of(&owner).count() >= MOST_PROVIDERS {
        return Err(ApiError(StatusCode::CONFLICT, TOO_MANY_PROVIDERS));
    }
    commit(async move {
        harnesses.save_own_provider(provider, key).await?;
        Ok(Json(settings_of(&harnesses, &owner)))
    })
    .await
}

fn known_provider(harnesses: &Harnesses, owner: &str, id: &str) -> Result<OwnProvider, ApiError> {
    harnesses
        .state()
        .own_providers
        .get(&at(owner, id))
        .cloned()
        .ok_or(ApiError(StatusCode::NOT_FOUND, PROVIDER_UNKNOWN))
}

async fn change(
    State(auth): State<HostedAuth>,
    Extension(scope): Extension<Scope>,
    headers: HeaderMap,
    provider: Result<Path<String>, PathRejection>,
    body: Result<Json<TypedProvider>, JsonRejection>,
) -> Settings {
    let (owner, harnesses) = owner_and_harnesses(&auth, &headers, scope).await?;
    let known = known_provider(&harnesses, &owner, &path_value(provider)?)?;
    let (provider, key) = json_body(body)?.read(&harnesses, &owner, Some(&known))?;
    let key_stays = known.origin() == provider.origin();
    commit(async move {
        if !key_stays && key.is_none() {
            harnesses.forget_key(&owner, &provider.id).await?;
        }
        harnesses.save_own_provider(provider, key).await?;
        Ok(Json(settings_of(&harnesses, &owner)))
    })
    .await
}

async fn remove(
    State(auth): State<HostedAuth>,
    Extension(scope): Extension<Scope>,
    headers: HeaderMap,
    provider: Result<Path<String>, PathRejection>,
) -> Settings {
    let (owner, harnesses) = owner_and_harnesses(&auth, &headers, scope).await?;
    let known = known_provider(&harnesses, &owner, &path_value(provider)?)?;
    commit(async move {
        harnesses.forget_own_provider(&known).await?;
        Ok(Json(settings_of(&harnesses, &owner)))
    })
    .await
}
