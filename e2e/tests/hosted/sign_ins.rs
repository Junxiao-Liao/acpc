use acpc_e2e::hosted_support::cloud_runtime::connect_cloud_database;
use acpc_e2e::hosted_support::{
    EMAIL, HostedFixture, HostedHost, SECOND_EMAIL, cloud_enabled, extract_otp, native_auth,
    otp_request,
};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tempfile::TempDir;

async fn session_status(host: &HostedHost, token: &str) -> anyhow::Result<StatusCode> {
    let (status, _) = host
        .api_json(Method::GET, "/api/auth/session", token, None)
        .await?;
    Ok(status)
}

async fn sign_out(host: &HostedHost, token: &str) -> anyhow::Result<()> {
    let (status, body) = host
        .api_json(Method::POST, "/api/auth/logout", token, None)
        .await?;
    anyhow::ensure!(status == StatusCode::NO_CONTENT, "{status} {body}");
    Ok(())
}

#[tokio::test]
async fn a_sign_in_outlives_a_restart_until_its_address_is_taken_off_the_list() -> anyhow::Result<()>
{
    let root = TempDir::new()?;
    let mut fixture = HostedFixture::auth(root.path()).await?;
    let host = fixture.start().await?;
    let token = native_auth(&host, &mut fixture.smtp, EMAIL).await?;
    host.stop().await?;
    let host = fixture.start().await?;
    assert_eq!(session_status(&host, &token).await?, StatusCode::OK);
    host.stop().await?;
    let config = root.path().join("hosted-auth.json");
    let mut settings: Value = serde_json::from_slice(&std::fs::read(&config)?)?;
    settings["allowlist"] = json!([SECOND_EMAIL]);
    std::fs::write(&config, serde_json::to_vec(&settings)?)?;
    let host = fixture.start().await?;
    assert_eq!(
        session_status(&host, &token).await?,
        StatusCode::UNAUTHORIZED
    );
    Ok(())
}

#[tokio::test]
async fn a_signed_out_sign_in_stays_ended_after_a_restart_of_an_older_database()
-> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let root = TempDir::new()?;
    let mut fixture = HostedFixture::cloud(root.path()).await?;
    let host = fixture.start().await?;
    let token = native_auth(&host, &mut fixture.smtp, EMAIL).await?;
    let (status, chat) = host
        .api_json(
            Method::POST,
            "/api/cloud/chats",
            &token,
            Some(&json!({"title":"before the update"})),
        )
        .await?;
    assert_eq!(status, StatusCode::CREATED, "{chat}");
    host.stop().await?;
    {
        let database = connect_cloud_database(&root.path().join("cloud.sqlite3")).await?;
        database.execute("DROP TABLE ended_sign_ins", ()).await?;
        database.execute("PRAGMA user_version = 2", ()).await?;
    }
    let host = fixture.start().await?;
    let (status, chats) = host
        .api_json(Method::GET, "/api/cloud/chats", &token, None)
        .await?;
    assert_eq!((status, chats), (StatusCode::OK, json!([chat])));
    let other = native_auth(&host, &mut fixture.smtp, EMAIL).await?;
    sign_out(&host, &token).await?;
    host.stop().await?;
    let host = fixture.start().await?;
    assert_eq!(
        session_status(&host, &token).await?,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(session_status(&host, &other).await?, StatusCode::OK);
    Ok(())
}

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
