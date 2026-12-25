use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, Instant};

use acpc_e2e::hosted_support::{EMAIL, HostedFixture, ORIGIN, SECOND_EMAIL, otp_request_from};
use futures_util::{StreamExt, TryStreamExt, stream};
use tempfile::TempDir;

const BROWSER: &[(&str, &str)] = &[("Origin", ORIGIN)];

#[tokio::test]
async fn many_addresses_neither_lock_out_a_new_one_nor_free_a_limited_one() -> anyhow::Result<()> {
    const OTHER_ADDRESSES: u32 = 1_024;
    let root = TempDir::new()?;
    let mut fixture = HostedFixture::auth(root.path()).await?;
    let host = fixture.start().await?;
    let address =
        |index: u32| IpAddr::V4(Ipv4Addr::from_bits(Ipv4Addr::LOCALHOST.to_bits() + index));
    let limited = address(1);
    let started = Instant::now();
    for _ in 0..10 {
        otp_request_from(limited, &host, "unknown@example.test", BROWSER).await?;
    }
    stream::iter(2..2 + OTHER_ADDRESSES)
        .map(|index| otp_request_from(address(index), &host, "unknown@example.test", BROWSER))
        .buffer_unordered(16)
        .try_collect::<()>()
        .await?;
    otp_request_from(limited, &host, SECOND_EMAIL, BROWSER).await?;
    otp_request_from(address(2 + OTHER_ADDRESSES), &host, EMAIL, BROWSER).await?;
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
