use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use acpc_e2e::hosted_support::{
    EMAIL, HostedFixture, HostedHost, ORIGIN, RawResponse, SECOND_EMAIL, otp_verify,
    post_otp_request,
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
    email: &str,
    header: &str,
    address: &str,
) -> anyhow::Result<RawResponse> {
    post_otp_request(host, email, &[("Origin", ORIGIN), (header, address)]).await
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
    const OTHER_VISITORS: u32 = 1_024;
    let root = acpc_e2e::temporary_folder()?;
    let mut fixture = HostedFixture::auth(root.path()).await?;
    let host = fixture.start().await?;
    let started = Instant::now();
    for _ in 0..10 {
        let answer = request_from(&host, "unknown@example.test", TUNNEL, LIMITED).await?;
        assert_eq!(answer.status, StatusCode::ACCEPTED);
    }
    stream::iter(0..OTHER_VISITORS)
        .map(|index| {
            let host = &host;
            async move { request_from(host, "unknown@example.test", TUNNEL, &visitor(index)).await }
        })
        .buffer_unordered(16)
        .try_for_each(|answer| async move {
            anyhow::ensure!(answer.status == StatusCode::ACCEPTED, "{answer:?}");
            Ok(())
        })
        .await?;
    assert_try_again_later(&request_from(&host, SECOND_EMAIL, TUNNEL, LIMITED).await?);
    let newcomer = request_from(&host, EMAIL, TUNNEL, &visitor(OTHER_VISITORS)).await?;
    assert_eq!(newcomer.status, StatusCode::ACCEPTED);
    assert!(
        started.elapsed() < Duration::from_secs(60),
        "the limits of the first requests had already ended"
    );
    let delivery = fixture.smtp.next_delivery().await?;
    assert_eq!(delivery.recipient.as_deref(), Some(EMAIL));
    fixture
        .smtp
        .expect_no_delivery(Duration::from_secs(1))
        .await?;
    Ok(())
}

#[tokio::test]
async fn a_limited_visitor_reads_how_long_to_wait_and_nobody_else_is_limited() -> anyhow::Result<()>
{
    let root = acpc_e2e::temporary_folder()?;
    let fixture = HostedFixture::auth(root.path()).await?;
    let host = fixture.start().await?;
    let from = [("Origin", ORIGIN), (PROXY, LIMITED)];
    for _ in 0..30 {
        let answer = otp_verify(&host, "unknown@example.test", "000000", &from).await?;
        assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    }
    assert_try_again_later(&otp_verify(&host, EMAIL, "000000", &from).await?);
    for headers in [
        vec![("Origin", ORIGIN)],
        vec![("Origin", ORIGIN), (PROXY, "198.51.100.2")],
        vec![
            ("Origin", ORIGIN),
            (PROXY, LIMITED),
            (TUNNEL, "2001:db8::1"),
        ],
    ] {
        let answer = otp_verify(&host, EMAIL, "000000", &headers).await?;
        assert_eq!(answer.status, StatusCode::UNAUTHORIZED, "{headers:?}");
    }
    let unclear = [
        ("Origin", ORIGIN),
        (TUNNEL, "198.51.100.3"),
        (TUNNEL, "198.51.100.4"),
    ];
    for _ in 0..30 {
        let answer = otp_verify(&host, "unknown@example.test", "000000", &unclear).await?;
        assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    }
    assert_try_again_later(&otp_verify(&host, EMAIL, "000000", &unclear).await?);
    let nonsense = [("Origin", ORIGIN), (TUNNEL, "nobody")];
    assert_try_again_later(&otp_verify(&host, EMAIL, "000000", &nonsense).await?);
    Ok(())
}
