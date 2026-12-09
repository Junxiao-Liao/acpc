use std::convert::Infallible;
use std::time::Duration;

use axum::extract::{Extension, State};
use axum::http::HeaderMap;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures_util::stream;
use tokio::time::sleep;

use super::store::CloudCatalog;
use crate::ApiError;
use crate::hosted_auth::HostedAuth;
use crate::hosted_stream::StreamAccess;

pub(super) async fn changes(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let access = StreamAccess::open(auth, &headers).await?;
    let changes = catalog.watch_catalog(access.owner());
    let feed = stream::unfold(
        (access, changes, true),
        |(access, mut changes, mut notify)| async move {
            loop {
                if !access.valid().await {
                    return None;
                }
                if notify {
                    return Some((
                        Ok::<_, Infallible>(Event::default().event("catalog_changed").data("{}")),
                        (access, changes, false),
                    ));
                }
                tokio::select! {
                    changed = changes.changed() => {
                        changed.ok()?;
                        notify = true;
                    }
                    _ = sleep(Duration::from_secs(1)) => {}
                }
            }
        },
    );
    Ok(Sse::new(feed)
        .keep_alive(
            KeepAlive::new()
                .interval(Duration::from_secs(15))
                .text("keepalive"),
        )
        .into_response())
}
