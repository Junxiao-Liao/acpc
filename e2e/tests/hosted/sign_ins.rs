use acpc_e2e::hosted_support::{EMAIL, HostedFixture, extract_otp, otp_request};
use tempfile::TempDir;

#[tokio::test]
async fn a_mail_that_was_refused_once_arrives_with_the_next_try() -> anyhow::Result<()> {
    let root = TempDir::new()?;
    let mut fixture = HostedFixture::auth(root.path()).await?;
    let host = fixture.start().await?;
    fixture.smtp.refuse_next_mail();
    otp_request(&host, EMAIL, &[]).await?;
    let delivery = fixture.smtp.next_delivery().await?;
    assert_eq!(delivery.recipient.as_deref(), Some(EMAIL));
    extract_otp(&delivery.data)?;
    Ok(())
}
