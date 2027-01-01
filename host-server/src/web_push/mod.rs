mod crypto;
mod strings;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use acpc_core::transport::build_https_client;
use anyhow::ensure;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Json, State};
use axum::http::{HeaderMap, StatusCode};
use axum::{Router, routing};
use futures_util::{StreamExt, stream};
use reqwest::Client;
use rust_i18n::t;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::ApiError;
use crate::extract::json_body;
use crate::hosted_auth::{self, HostedAuth};

pub(crate) use self::crypto::NewVapidKeys;
use self::crypto::{VapidKeys, encrypt_aes128gcm};
use self::strings::{
    INVALID_PUSH_ENDPOINT, INVALID_PUSH_SUBSCRIPTION_KEYS, INVALID_VAPID_SUBJECT,
    MISSING_VAPID_PRIVATE_KEY_ENV, WEB_PUSH_UNAVAILABLE,
};

const MAX_SUBSCRIPTIONS_PER_OWNER: usize = 256;
const PUSHES_AT_ONCE: usize = 16;
const KEPT_FOR_A_SLEEPING_PHONE_SECONDS: &str = "86400";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct VapidConfig {
    pub public_key: String,
    pub private_key_env: String,
    pub subject: String,
    #[serde(default)]
    pub allow_loopback_endpoints: bool,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PushKeys {
    pub p256dh: String,
    pub auth: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PushSubscription {
    pub endpoint: String,
    pub keys: PushKeys,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UnsubscribeBody {
    endpoint: String,
}

#[derive(Clone)]
pub(crate) struct WebPushService {
    keys: Arc<VapidKeys>,
    allow_loopback_endpoints: bool,
    subscriptions: Arc<Mutex<BTreeMap<String, Vec<PushSubscription>>>>,
    client: Client,
}

impl WebPushService {
    pub(crate) fn from_config(config: &VapidConfig) -> anyhow::Result<Self> {
        ensure!(
            config.subject.starts_with("mailto:") || config.subject.starts_with("https://"),
            t!(INVALID_VAPID_SUBJECT).to_string()
        );
        let private_raw = std::env::var(&config.private_key_env)
            .map_err(|_| anyhow::anyhow!(t!(MISSING_VAPID_PRIVATE_KEY_ENV).to_string()))?;
        let keys = VapidKeys::load(&config.public_key, &private_raw, config.subject.clone())?;
        let client = build_https_client(|| {
            Client::builder()
                .timeout(Duration::from_secs(10))
                .redirect(reqwest::redirect::Policy::none())
        })?;
        Ok(Self {
            keys: Arc::new(keys),
            allow_loopback_endpoints: config.allow_loopback_endpoints,
            subscriptions: Arc::new(Mutex::new(BTreeMap::new())),
            client,
        })
    }

    pub(crate) fn public_key(&self) -> &str {
        &self.keys.public_key_b64
    }

    pub(crate) async fn subscribe(
        &self,
        owner: &str,
        subscription: PushSubscription,
    ) -> Result<(), ApiError> {
        self.validate_endpoint(&subscription.endpoint)?;
        encrypt_aes128gcm(b"probe", &subscription.keys.p256dh, &subscription.keys.auth)
            .map_err(|_| ApiError(StatusCode::BAD_REQUEST, INVALID_PUSH_SUBSCRIPTION_KEYS))?;
        let mut all = self.subscriptions.lock().await;
        for list in all.values_mut() {
            list.retain(|item| item.endpoint != subscription.endpoint);
        }
        let list = all.entry(owner.to_owned()).or_default();
        if list.len() >= MAX_SUBSCRIPTIONS_PER_OWNER {
            list.remove(0);
        }
        list.push(subscription);
        Ok(())
    }

    pub(crate) async fn unsubscribe(&self, owner: &str, endpoint: &str) {
        let mut all = self.subscriptions.lock().await;
        if let Some(list) = all.get_mut(owner) {
            list.retain(|item| item.endpoint != endpoint);
        }
    }

    pub(crate) fn notify_owner(&self, owner: &str, title: String, body: String, decision: Uuid) {
        let service = self.clone();
        let owner = owner.to_owned();
        tokio::spawn(async move {
            let targets = {
                let all = service.subscriptions.lock().await;
                all.get(&owner).cloned().unwrap_or_default()
            };
            let Ok(payload) = serde_json::to_vec(&json!({
                "title": title,
                "body": body,
                "tag": format!("acpc-decision-{decision}"),
            })) else {
                return;
            };
            let topic = decision.simple().to_string();
            stream::iter(&targets)
                .for_each_concurrent(PUSHES_AT_ONCE, |target| {
                    service.send(&owner, target, &payload, &topic)
                })
                .await;
        });
    }

    async fn send(&self, owner: &str, target: &PushSubscription, payload: &[u8], topic: &str) {
        let expires_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |now| now.as_secs() + 12 * 3600);
        let Ok(url) = reqwest::Url::parse(&target.endpoint) else {
            return;
        };
        let audience = url.origin().ascii_serialization();
        let Ok(authorization) = self.keys.authorization_header(&audience, expires_at) else {
            return;
        };
        let Ok(encrypted) = encrypt_aes128gcm(payload, &target.keys.p256dh, &target.keys.auth)
        else {
            return;
        };
        let response = self
            .client
            .post(url)
            .header("Authorization", authorization)
            .header("Content-Encoding", "aes128gcm")
            .header("Content-Type", "application/octet-stream")
            .header("TTL", KEPT_FOR_A_SLEEPING_PHONE_SECONDS)
            .header("Topic", topic)
            .header("Urgency", "high")
            .body(encrypted)
            .send()
            .await;
        if response.is_ok_and(|response| matches!(response.status().as_u16(), 404 | 410)) {
            self.unsubscribe(owner, &target.endpoint).await;
        }
    }

    fn validate_endpoint(&self, endpoint: &str) -> Result<(), ApiError> {
        let url = reqwest::Url::parse(endpoint)
            .map_err(|_| ApiError(StatusCode::BAD_REQUEST, INVALID_PUSH_ENDPOINT))?;
        let allowed_scheme = url.scheme() == "https"
            || (self.allow_loopback_endpoints
                && url.scheme() == "http"
                && url.host_str() == Some("127.0.0.1"));
        if !allowed_scheme || !url.username().is_empty() || url.password().is_some() {
            return Err(ApiError(StatusCode::BAD_REQUEST, INVALID_PUSH_ENDPOINT));
        }
        Ok(())
    }
}

pub(crate) fn router() -> Router<HostedAuth> {
    Router::new()
        .route("/api/push/vapid-key", routing::get(vapid_key))
        .route(
            "/api/push/subscribe",
            routing::post(subscribe).delete(unsubscribe),
        )
}

async fn vapid_key(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    hosted_auth::authenticated_name(&auth, &headers).await?;
    let push = auth
        .web_push
        .as_ref()
        .ok_or(ApiError(StatusCode::NOT_FOUND, WEB_PUSH_UNAVAILABLE))?;
    Ok(Json(json!({"public_key": push.public_key()})))
}

async fn subscribe(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    body: Result<Json<PushSubscription>, JsonRejection>,
) -> Result<StatusCode, ApiError> {
    let owner = hosted_auth::authenticated_name(&auth, &headers).await?;
    let push = auth
        .web_push
        .as_ref()
        .ok_or(ApiError(StatusCode::NOT_FOUND, WEB_PUSH_UNAVAILABLE))?;
    let subscription = json_body(body)?;
    push.subscribe(&owner, subscription).await?;
    Ok(StatusCode::CREATED)
}

async fn unsubscribe(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    body: Result<Json<UnsubscribeBody>, JsonRejection>,
) -> Result<StatusCode, ApiError> {
    let owner = hosted_auth::authenticated_name(&auth, &headers).await?;
    let push = auth
        .web_push
        .as_ref()
        .ok_or(ApiError(StatusCode::NOT_FOUND, WEB_PUSH_UNAVAILABLE))?;
    let body = json_body(body)?;
    push.unsubscribe(&owner, &body.endpoint).await;
    Ok(StatusCode::NO_CONTENT)
}
