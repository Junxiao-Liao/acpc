use acpc_e2e::hosted_support::HostedHost;
use anyhow::{Context, ensure};
use reqwest::{Response, StatusCode, header};
use std::time::Duration;
use tempfile::TempDir;
use tokio::time::timeout;

use super::remote_works::support::register_bridge;

const LIVE_CHANGES: &str = "/api/live/changes";
const DEADLINE: Duration = Duration::from_secs(20);

async fn open(host: &HostedHost, path: &str, token: Option<&str>) -> anyhow::Result<Response> {
    let request = host
        .client
        .get(host.url(path))
        .header(header::ACCEPT, "text/event-stream");
    let request = match token {
        Some(token) => request.bearer_auth(token),
        None => request,
    };
    Ok(timeout(DEADLINE, request.send())
        .await
        .context("stream request exceeded deadline")??)
}

async fn open_live(host: &HostedHost, token: &str) -> anyhow::Result<Response> {
    let mut response = open(host, LIVE_CHANGES, Some(token)).await?;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        response
            .headers()
            .get(header::CONTENT_TYPE)
            .is_some_and(|v| v.as_bytes().starts_with(b"text/event-stream"))
    );
    timeout(DEADLINE, async {
        let mut first = Vec::new();
        while !first.windows(2).any(|pair| pair == b"\n\n") {
            first.extend_from_slice(
                &response
                    .chunk()
                    .await?
                    .context("stream ended before initial event")?,
            );
            ensure!(first.len() <= 4096, "oversized initial event");
        }
        let first = std::str::from_utf8(&first)?;
        assert!(
            first.lines().any(|line| line == "event: live_changed"),
            "{first:?}"
        );
        assert!(first.lines().any(|line| line == "data: {}"), "{first:?}");
        Ok::<_, anyhow::Error>(())
    })
    .await
    .context("missing initial SSE frame")??;
    Ok(response)
}

async fn read_to_the_end(mut stream: Response) -> anyhow::Result<()> {
    timeout(DEADLINE, async {
        while stream.chunk().await?.is_some() {}
        Ok::<_, anyhow::Error>(())
    })
    .await
    .context("a stream stayed open")?
}

#[tokio::test]
async fn signing_out_ends_every_stream_of_the_sign_in() -> anyhow::Result<()> {
    let root = TempDir::new()?;
    let (host, token) = HostedHost::start_and_login(root.path()).await?;
    assert_eq!(
        open(&host, LIVE_CHANGES, None).await?.status(),
        StatusCode::UNAUTHORIZED
    );
    let (_bridge, work) = register_bridge(&host, &token).await?;
    let live = open_live(&host, &token).await?;
    let events = open(&host, &format!("/api/works/{work}/stream"), Some(&token)).await?;
    assert_eq!(events.status(), StatusCode::OK);
    assert_eq!(
        host.client
            .post(host.url("/api/auth/logout"))
            .bearer_auth(&token)
            .timeout(DEADLINE)
            .send()
            .await?
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        open(&host, LIVE_CHANGES, Some(&token)).await?.status(),
        StatusCode::UNAUTHORIZED
    );
    tokio::try_join!(read_to_the_end(live), read_to_the_end(events))?;
    Ok(())
}

#[cfg(target_os = "linux")]
mod many_streams {
    use acpc_e2e::hosted_support::{EMAIL, HostedFixture, SECOND_EMAIL, native_auth};
    use futures_util::future::join_all;
    use reqwest::Response;
    use std::time::Duration;
    use tempfile::TempDir;
    use tokio::time::timeout;

    use super::{open_live, read_to_the_end};

    const STREAMS_OF_ONE_PERSON: usize = 256;

    async fn is_open(stream: &mut Response) -> bool {
        timeout(Duration::from_millis(100), async {
            while let Ok(Some(_)) = stream.chunk().await {}
        })
        .await
        .is_err()
    }

    #[tokio::test]
    async fn a_person_with_very_many_streams_loses_only_the_oldest() -> anyhow::Result<()> {
        let root = TempDir::new()?;
        let mut fixture = HostedFixture::auth(root.path()).await?;
        let host = fixture.start().await?;
        let token = native_auth(&host, &mut fixture.smtp, EMAIL).await?;
        let other_token = native_auth(&host, &mut fixture.smtp, SECOND_EMAIL).await?;

        let mut of_the_other = open_live(&host, &other_token).await?;
        let oldest = open_live(&host, &token).await?;
        let mut second = open_live(&host, &token).await?;
        let mut later = Vec::new();
        for opened in join_all((2..STREAMS_OF_ONE_PERSON).map(|_| open_live(&host, &token))).await {
            later.push(opened?);
        }
        later.push(open_live(&host, &token).await?);

        read_to_the_end(oldest).await?;
        assert!(is_open(&mut second).await);
        assert!(is_open(&mut of_the_other).await);

        drop(later);
        let _again = open_live(&host, &token).await?;
        assert!(is_open(&mut second).await);
        Ok(())
    }
}
