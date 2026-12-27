use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use acpc_core::diagnostics::register_secret;
use anyhow::Context;
use lettre::Address;
use lettre::message::Mailbox;
use serde::Deserialize;

use super::delivery::{self, Delivery};
use super::strings::{
    NOT_A_PUBLIC_ORIGIN, NOT_AN_EMAIL_ADDRESS, SIGNING_KEY_FORMAT, VARIABLE_NOT_SET,
};
use crate::config_file::{self, invalid};
use crate::web_push::{VapidConfig, WebPushService};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AuthConfigFile {
    public_origin: String,
    #[serde(default)]
    admin: Option<String>,
    #[serde(default)]
    allowlist: Vec<String>,
    signing_key_env: String,
    sender: String,
    delivery: DeliveryConfig,
    cloud_database: Option<PathBuf>,
    #[serde(default)]
    vapid: Option<VapidConfig>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum DeliveryConfig {
    Resend {
        api_key_env: String,
    },
    Brevo {
        api_key_env: String,
    },
    Smtp {
        hostname: String,
        port: u16,
        username_env: String,
        password_env: String,
        ca_certificate: Option<PathBuf>,
    },
}

pub(crate) struct AuthSettings {
    pub public_origin: String,
    pub authority: String,
    pub admin: Option<String>,
    pub allowlist: BTreeSet<String>,
    pub signing_key: [u8; 32],
    pub sender: String,
    pub delivery: Delivery,
    pub cloud_database: Option<PathBuf>,
    pub web_push: Option<WebPushService>,
}

pub(crate) async fn load(path: &Path) -> anyhow::Result<AuthSettings> {
    let config: AuthConfigFile = config_file::read(path).await?;
    let (public_origin, authority) = normalize_origin(&config.public_origin)?;
    let allowlist = config
        .allowlist
        .iter()
        .enumerate()
        .map(|(index, email)| {
            normalize_email(email)
                .ok_or_else(|| invalid(&format!("allowlist[{index}]"), NOT_AN_EMAIL_ADDRESS))
        })
        .collect::<anyhow::Result<BTreeSet<_>>>()?;
    let admin = config
        .admin
        .map(|email| normalize_email(&email).ok_or_else(|| invalid("admin", NOT_AN_EMAIL_ADDRESS)))
        .transpose()?;
    let sender = parse_sender(&config.sender)?;
    let signing_key = read_signing_key(&config.signing_key_env)?;
    let config_dir = path.parent().unwrap_or_else(|| Path::new("."));
    let delivery = delivery::build(&config.delivery, config_dir).await?;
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
        allowlist,
        signing_key,
        sender,
        delivery,
        cloud_database: config.cloud_database,
        web_push,
    })
}

pub(crate) fn normalize_email(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty()
        || trimmed.len() > 254
        || !trimmed.is_ascii()
        || trimmed
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
    {
        return None;
    }
    let mut parts = trimmed.split('@');
    let local = parts.next()?;
    let domain = parts.next()?;
    if parts.next().is_some() || local.is_empty() || domain.is_empty() {
        return None;
    }
    let normalized = trimmed.to_ascii_lowercase();
    normalized.parse::<Address>().ok()?;
    Some(normalized)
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

fn parse_sender(input: &str) -> anyhow::Result<String> {
    input
        .trim()
        .parse::<Mailbox>()
        .ok()
        .filter(|mailbox| mailbox.name.is_none())
        .map(|mailbox| mailbox.email.to_string())
        .ok_or_else(|| invalid("sender", NOT_AN_EMAIL_ADDRESS))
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
