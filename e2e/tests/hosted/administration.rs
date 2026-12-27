use std::path::Path;

use acpc_e2e::hosted_support::{
    EMAIL, HostedFixture, HostedHost, SECOND_EMAIL, cloud_enabled, native_auth, otp_request,
};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

fn change_settings(root: &Path, change: impl Fn(&mut Value)) -> anyhow::Result<()> {
    let config = root.join("hosted-auth.json");
    let mut settings: Value = serde_json::from_slice(&std::fs::read(&config)?)?;
    change(&mut settings);
    std::fs::write(&config, serde_json::to_vec(&settings)?)?;
    Ok(())
}

async fn people(host: &HostedHost, token: &str) -> anyhow::Result<(StatusCode, Value)> {
    host.api_json(Method::GET, "/api/admin/people", token, None)
        .await
}

async fn add(host: &HostedHost, token: &str, email: &str) -> anyhow::Result<(StatusCode, Value)> {
    let body = json!({"email":email});
    host.api_json(Method::POST, "/api/admin/people", token, Some(&body))
        .await
}

async fn remove(host: &HostedHost, token: &str, email: &str) -> anyhow::Result<StatusCode> {
    let path = format!("/api/admin/people/{email}");
    Ok(host
        .api_json(Method::DELETE, &path, token, None)
        .await?
        .0)
}

async fn session(host: &HostedHost, token: &str) -> anyhow::Result<(StatusCode, Value)> {
    host.api_json(Method::GET, "/api/auth/session", token, None)
        .await
}

#[tokio::test]
async fn the_admin_adds_and_removes_people() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let root = acpc_e2e::temporary_folder()?;
    let mut fixture = HostedFixture::cloud(root.path()).await?;
    change_settings(root.path(), |settings| {
        settings["admin"] = json!(EMAIL);
        settings["allowlist"] = json!([]);
    })?;
    let host = fixture.start().await?;
    let admin = native_auth(&host, &mut fixture.smtp, EMAIL).await?;
    assert_eq!(session(&host, &admin).await?.1["admin"], true);
    let (status, _) = add(&host, &admin, "not an address").await?;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, listed) = add(&host, &admin, SECOND_EMAIL).await?;
    assert_eq!(status, StatusCode::OK, "{listed}");
    let both = json!([
        {"email":EMAIL,"admin":true},
        {"email":SECOND_EMAIL,"admin":false},
    ]);
    assert_eq!(listed, both);

    let friend = native_auth(&host, &mut fixture.smtp, SECOND_EMAIL).await?;
    assert_eq!(session(&host, &friend).await?.1, json!({"email":SECOND_EMAIL}));
    assert_eq!(people(&host, &friend).await?.0, StatusCode::FORBIDDEN);
    assert_eq!(
        add(&host, &friend, "other@example.test").await?.0,
        StatusCode::FORBIDDEN
    );
    let mut stream = host
        .client
        .get(host.url("/api/live/changes"))
        .bearer_auth(&friend)
        .send()
        .await?;
    assert_eq!(stream.status(), StatusCode::OK);

    assert_eq!(remove(&host, &admin, EMAIL).await?, StatusCode::CONFLICT);
    assert_eq!(remove(&host, &admin, SECOND_EMAIL).await?, StatusCode::OK);
    assert_eq!(session(&host, &friend).await?.0, StatusCode::UNAUTHORIZED);
    let ended = async { while let Ok(Some(_)) = stream.chunk().await {} };
    tokio::time::timeout(std::time::Duration::from_secs(5), ended).await?;

    host.stop().await?;
    let host = fixture.start().await?;
    assert_eq!(session(&host, &friend).await?.0, StatusCode::UNAUTHORIZED);
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    assert_eq!(add(&host, &admin, SECOND_EMAIL).await?.0, StatusCode::OK);
    assert_eq!(session(&host, &friend).await?.0, StatusCode::UNAUTHORIZED);
    Ok(())
}

#[tokio::test]
async fn an_allowlist_is_taken_over_once() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let root = acpc_e2e::temporary_folder()?;
    let mut fixture = HostedFixture::cloud(root.path()).await?;
    let host = fixture.start().await?;
    let friend = native_auth(&host, &mut fixture.smtp, SECOND_EMAIL).await?;
    assert_eq!(people(&host, &friend).await?.0, StatusCode::FORBIDDEN);
    host.stop().await?;
    change_settings(root.path(), |settings| settings["admin"] = json!(EMAIL))?;
    let host = fixture.start().await?;
    assert_eq!(session(&host, &friend).await?.0, StatusCode::OK);
    let admin = native_auth(&host, &mut fixture.smtp, EMAIL).await?;
    assert_eq!(remove(&host, &admin, SECOND_EMAIL).await?, StatusCode::OK);
    host.stop().await?;
    let host = fixture.start().await?;
    assert_eq!(session(&host, &friend).await?.0, StatusCode::UNAUTHORIZED);
    assert_eq!(
        otp_request(&host, SECOND_EMAIL).await?.status(),
        StatusCode::ACCEPTED
    );
    Ok(())
}
