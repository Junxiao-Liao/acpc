use std::path::{Path, PathBuf};

use acpc_core::diagnostics::register_secret;
use anyhow::{Context, ensure};
use serde::Deserialize;

use super::names::normalize_name;
use super::passwords::is_password_hash;
use super::strings::{
    NOT_A_PASSWORD_HASH, NOT_A_PUBLIC_ORIGIN, NOT_AN_ACCOUNT_NAME, SIGNING_KEY_FORMAT,
    VARIABLE_NOT_SET,
};
use crate::config_file::{self, invalid};
use crate::web_push::{VapidConfig, WebPushService};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AuthConfigFile {
    public_origin: String,
    admin: AdminConfig,
    signing_key_env: String,
    cloud_database: Option<PathBuf>,
    #[serde(default)]
    vapid: Option<VapidConfig>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AdminConfig {
    name: String,
    password_hash: String,
}

pub(crate) struct AuthSettings {
    pub public_origin: String,
    pub authority: String,
    pub admin: String,
    pub admin_password_hash: String,
    pub signing_key: [u8; 32],
    pub cloud_database: Option<PathBuf>,
    pub web_push: Option<WebPushService>,
}

pub(crate) async fn load(path: &Path) -> anyhow::Result<AuthSettings> {
    let config: AuthConfigFile = config_file::read(path).await?;
    let (public_origin, authority) = normalize_origin(&config.public_origin)?;
    let admin = normalize_name(&config.admin.name)
        .ok_or_else(|| invalid("admin.name", NOT_AN_ACCOUNT_NAME))?;
    ensure!(
        is_password_hash(&config.admin.password_hash),
        invalid("admin.password_hash", NOT_A_PASSWORD_HASH)
    );
    let signing_key = read_signing_key(&config.signing_key_env)?;
    let web_push = config
        .vapid
        .as_ref()
        .map(WebPushService::from_config)
        .transpose()
        .context("vapid")?;
    Ok(AuthSettings {
        public_origin,
        authority,
        admin,
        admin_password_hash: config.admin.password_hash,
        signing_key,
        cloud_database: config.cloud_database,
        web_push,
    })
}

pub(crate) fn normalize_origin(input: &str) -> anyhow::Result<(String, String)> {
    reqwest::Url::parse(input)
        .ok()
        .filter(is_public_origin)
        .and_then(|url| {
            let origin = url.origin().ascii_serialization();
            let authority = origin.strip_prefix("https://")?.to_owned();
            Some((origin, authority))
        })
        .ok_or_else(|| invalid("public_origin", NOT_A_PUBLIC_ORIGIN))
}

fn is_public_origin(url: &reqwest::Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && url.path() == "/"
        && url.domain().is_some_and(|domain| domain != "localhost")
}

fn read_signing_key(environment_name: &str) -> anyhow::Result<[u8; 32]> {
    let encoded = read_secret("signing_key_env", environment_name)?;
    hex::decode(encoded)
        .ok()
        .and_then(|key| key.try_into().ok())
        .ok_or_else(|| invalid("signing_key_env", SIGNING_KEY_FORMAT))
}

pub(super) fn read_secret(field: &str, environment_name: &str) -> anyhow::Result<String> {
    let secret = read_variable(field, environment_name)?;
    register_secret(&secret);
    Ok(secret)
}

pub(super) fn read_variable(field: &str, environment_name: &str) -> anyhow::Result<String> {
    std::env::var(environment_name)
        .ok()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| invalid(field, VARIABLE_NOT_SET))
}
