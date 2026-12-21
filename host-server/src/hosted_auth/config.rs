use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, ensure};
use lettre::Address;
use lettre::message::Mailbox;
use rust_i18n::t;
use serde::Deserialize;

use super::delivery::{self, Delivery};
use super::strings::{
    INVALID_ALLOWLIST, INVALID_CONFIGURATION, INVALID_PUBLIC_ORIGIN, INVALID_SENDER,
    INVALID_SIGNING_KEY,
};
use crate::web_push::{VapidConfig, WebPushService};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AuthConfigFile {
    public_origin: String,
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
    pub allowlist: BTreeSet<String>,
    pub signing_key: [u8; 32],
    pub sender: String,
    pub delivery: Delivery,
    pub cloud_database: Option<PathBuf>,
    pub web_push: Option<WebPushService>,
}

pub(crate) async fn load(path: &Path) -> anyhow::Result<AuthSettings> {
    let file = std::fs::File::open(path)?;
    let mut encoded = Vec::new();
    file.take(64 * 1024 + 1).read_to_end(&mut encoded)?;
    ensure!(
        encoded.len() <= 64 * 1024,
        t!(INVALID_CONFIGURATION).to_string()
    );
    let config: AuthConfigFile = serde_json::from_slice(&encoded)
        .map_err(|_| anyhow!(t!(INVALID_CONFIGURATION).to_string()))?;
    let (public_origin, authority) = normalize_origin(&config.public_origin)?;
    let mut allowlist = BTreeSet::new();
    ensure!(
        config.allowlist.len() <= 256,
        t!(INVALID_ALLOWLIST).to_string()
    );
    for email in &config.allowlist {
        let Some(normalized) = normalize_email(email) else {
            bail!(t!(INVALID_ALLOWLIST).to_string());
        };
        ensure!(
            allowlist.insert(normalized),
            t!(INVALID_ALLOWLIST).to_string()
        );
    }
    let signing_key = read_signing_key(&config.signing_key_env)?;
    let sender = parse_sender(&config.sender)?;
    let config_dir = path.parent().unwrap_or(Path::new("."));
    let delivery = delivery::build(&config.delivery, config_dir).await?;
    let web_push = config
        .vapid
        .as_ref()
        .map(WebPushService::from_config)
        .transpose()?;
    Ok(AuthSettings {
        public_origin,
        authority,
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

fn normalize_origin(input: &str) -> anyhow::Result<(String, String)> {
    let url =
        reqwest::Url::parse(input).map_err(|_| anyhow!(t!(INVALID_PUBLIC_ORIGIN).to_string()))?;
    ensure!(
        url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && url.path() == "/",
        t!(INVALID_PUBLIC_ORIGIN).to_string()
    );
    let Some(domain) = url.domain() else {
        bail!(t!(INVALID_PUBLIC_ORIGIN).to_string());
    };
    ensure!(domain != "localhost", t!(INVALID_PUBLIC_ORIGIN).to_string());
    let origin = url.origin().ascii_serialization();
    let Some(authority) = origin.strip_prefix("https://") else {
        bail!(t!(INVALID_PUBLIC_ORIGIN).to_string());
    };
    let authority = authority.to_owned();
    Ok((origin, authority))
}

fn parse_sender(input: &str) -> anyhow::Result<String> {
    let mailbox: Mailbox = input
        .trim()
        .parse()
        .map_err(|_| anyhow!(t!(INVALID_SENDER).to_string()))?;
    ensure!(mailbox.name.is_none(), t!(INVALID_SENDER).to_string());
    Ok(mailbox.email.to_string())
}

fn read_signing_key(environment_name: &str) -> anyhow::Result<[u8; 32]> {
    let encoded = std::env::var(environment_name)
        .map_err(|_| anyhow!(t!(INVALID_SIGNING_KEY).to_string()))?;
    let decoded = hex::decode(encoded).map_err(|_| anyhow!(t!(INVALID_SIGNING_KEY).to_string()))?;
    decoded
        .try_into()
        .map_err(|_| anyhow!(t!(INVALID_SIGNING_KEY).to_string()))
}
