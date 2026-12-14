use std::convert::Infallible;
use std::time::Duration;

use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router, routing};
use futures_util::stream;
use serde_json::Value;
use tokio::sync::watch;

use crate::hosted_auth::{self, HostedAuth};
use crate::hosted_stream::StreamAccess;

pub(crate) fn router() -> Router<HostedAuth> {
    Router::new()
        .route("/api/attention", routing::get(attention))
        .route("/api/live/changes", routing::get(live_changes))
}

async fn attention(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
) -> Result<Json<Vec<Value>>, crate::ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    let mut items = auth.remote_works.attention(&owner).await;
    items.extend(secret_attention(&auth, &owner).await);
    Ok(Json(items))
}

#[cfg(target_os = "linux")]
async fn secret_attention(auth: &HostedAuth, owner: &str) -> Vec<Value> {
    match &auth.secret_chats {
        Some(secret) => secret.attention(owner).await,
        None => Vec::new(),
    }
}

#[cfg(not(target_os = "linux"))]
async fn secret_attention(_auth: &HostedAuth, _owner: &str) -> Vec<Value> {
    Vec::new()
}

async fn live_changes(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
) -> Result<Response, crate::ApiError> {
    let access = StreamAccess::open(auth.clone(), &headers).await?;
    let owner = access.owner().to_owned();
    let works = auth.remote_works.subscribe_live(&owner);
    let secrets = secret_live(&auth, &owner);
    let stream = stream::unfold(
        (access, works, secrets, true),
        |(access, mut works, mut secrets, initial)| async move {
            if initial {
                return Some((event(), (access, works, secrets, false)));
            }
            loop {
                if !access.valid().await {
                    return None;
                }
                tokio::select! {
                    changed = works.changed() => {
                        if changed.is_err() {
                            return None;
                        }
                        return Some((event(), (access, works, secrets, false)));
                    }
                    changed = wait_secret(&mut secrets) => {
                        if !changed {
                            return None;
                        }
                        return Some((event(), (access, works, secrets, false)));
                    }
                    _ = tokio::time::sleep(Duration::from_secs(5)) => {}
                }
            }
        },
    );
    Ok(Sse::new(stream)
        .keep_alive(
            KeepAlive::new()
                .interval(Duration::from_secs(15))
                .text("keepalive"),
        )
        .into_response())
}

#[cfg(target_os = "linux")]
fn secret_live(auth: &HostedAuth, owner: &str) -> Option<watch::Receiver<()>> {
    auth.secret_chats
        .as_ref()
        .map(|secret| secret.subscribe_live(owner))
}

#[cfg(not(target_os = "linux"))]
fn secret_live(_auth: &HostedAuth, _owner: &str) -> Option<watch::Receiver<()>> {
    None
}

async fn wait_secret(secret: &mut Option<watch::Receiver<()>>) -> bool {
    match secret {
        Some(secret) => secret.changed().await.is_ok(),
        None => std::future::pending::<bool>().await,
    }
}

fn event() -> Result<SseEvent, Infallible> {
    Ok(SseEvent::default().event("live_changed").data("{}"))
}
