use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use acpc_e2e::hosted_support::{
    HostedFixture, HostedHost, NAME, ORIGIN, RawResponse, post_sign_in,
};
use futures_util::{StreamExt, TryStreamExt, stream};
use reqwest::StatusCode;

const TUNNEL: &str = "CF-Connecting-IP";
const PROXY: &str = "X-Acpc-Visitor-Address";
const LIMITED: &str = "198.51.100.1";

fn visitor(index: u32) -> String {
    Ipv4Addr::from_bits(Ipv4Addr::new(10, 0, 0, 0).to_bits() + index).to_string()
}

async fn request_from(
    host: &HostedHost,
    name: &str,
    header: &str,
    address: &str,
) -> anyhow::Result<RawResponse> {
    post_sign_in(
        host,
        name,
        "wrong",
        &[("Origin", ORIGIN), (header, address)],
    )
    .await
}

fn assert_try_again_later(answer: &RawResponse) {
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS, "{answer:?}");
    let seconds = answer
        .header("retry-after")
        .and_then(|value| value.parse::<u64>().ok());
    assert!(
        seconds.is_some_and(|seconds| (1..=60).contains(&seconds)),
        "{answer:?}"
    );
}

#[tokio::test]
async fn many_visitors_neither_lock_out_a_new_one_nor_free_a_limited_one() -> anyhow::Result<()> {
    const OTHER_VISITORS: u32 = 600;
    let root = acpc_e2e::temporary_folder()?;
    let fixture = HostedFixture::auth(root.path()).await?;
    let host = fixture.start().await?;
    let started = Instant::now();
    for index in 0..20 {
        let answer = request_from(&host, &format!("unknown-{index}"), TUNNEL, LIMITED).await?;
        assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    }
    stream::iter(0..OTHER_VISITORS)
        .map(|index| {
            let host = &host;
            async move { request_from(host, &format!("other-{index}"), TUNNEL, &visitor(index)).await }
        })
        .buffer_unordered(16)
        .try_for_each(|answer| async move {
            anyhow::ensure!(answer.status == StatusCode::UNAUTHORIZED, "{answer:?}");
            Ok(())
        })
        .await?;
    assert_try_again_later(&request_from(&host, NAME, TUNNEL, LIMITED).await?);
    let newcomer = request_from(&host, NAME, TUNNEL, &visitor(OTHER_VISITORS)).await?;
    assert_eq!(newcomer.status, StatusCode::UNAUTHORIZED);
    assert!(
        started.elapsed() < Duration::from_secs(60),
        "the limits of the first requests had already ended"
    );
    Ok(())
}

#[tokio::test]
async fn a_limited_visitor_reads_how_long_to_wait_and_nobody_else_is_limited() -> anyhow::Result<()>
{
    let root = acpc_e2e::temporary_folder()?;
    let fixture = HostedFixture::auth(root.path()).await?;
    let host = fixture.start().await?;
    let from = [("Origin", ORIGIN), (PROXY, LIMITED)];
    for index in 0..20 {
        let answer = post_sign_in(&host, &format!("unknown-{index}"), "wrong", &from).await?;
        assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    }
    assert_try_again_later(&post_sign_in(&host, NAME, "wrong", &from).await?);
    for headers in [
        vec![("Origin", ORIGIN)],
        vec![("Origin", ORIGIN), (PROXY, "198.51.100.2")],
        vec![
            ("Origin", ORIGIN),
            (PROXY, LIMITED),
            (TUNNEL, "2001:db8::1"),
        ],
    ] {
        let answer = post_sign_in(&host, NAME, "wrong", &headers).await?;
        assert_eq!(answer.status, StatusCode::UNAUTHORIZED, "{headers:?}");
    }
    let unclear = [
        ("Origin", ORIGIN),
        (TUNNEL, "198.51.100.3"),
        (TUNNEL, "198.51.100.4"),
    ];
    for index in 0..20 {
        let answer = post_sign_in(&host, &format!("unknown-{index}"), "wrong", &unclear).await?;
        assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    }
    assert_try_again_later(&post_sign_in(&host, NAME, "wrong", &unclear).await?);
    let nonsense = [("Origin", ORIGIN), (TUNNEL, "nobody")];
    assert_try_again_later(&post_sign_in(&host, NAME, "wrong", &nonsense).await?);
    Ok(())
}
