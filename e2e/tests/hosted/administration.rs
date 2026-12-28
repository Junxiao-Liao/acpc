use acpc_e2e::hosted_support::{
    ADMIN, HostedFixture, HostedHost, NAME, PASSWORD, native_auth, post_sign_in,
};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

async fn people(host: &HostedHost, token: &str) -> anyhow::Result<(StatusCode, Value)> {
    host.api_json(Method::GET, "/api/admin/people", token, None)
        .await
}

async fn add(host: &HostedHost, token: &str, name: &str) -> anyhow::Result<(StatusCode, Value)> {
    let body = json!({"name":name,"password":PASSWORD});
    host.api_json(Method::POST, "/api/admin/people", token, Some(&body))
        .await
}

async fn remove(host: &HostedHost, token: &str, name: &str) -> anyhow::Result<StatusCode> {
    let path = format!("/api/admin/people/{name}");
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
    let root = acpc_e2e::temporary_folder()?;
    let fixture = HostedFixture::cloud(root.path()).await?;
    let host = fixture.start().await?;
    let admin = native_auth(&host, ADMIN).await?;
    assert_eq!(session(&host, &admin).await?.1["admin"], true);
    let (status, _) = add(&host, &admin, "not a name").await?;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, listed) = add(&host, &admin, NAME).await?;
    assert_eq!(status, StatusCode::OK, "{listed}");
    assert_eq!(listed[0], json!({"name":ADMIN,"admin":true,"added_at":listed[0]["added_at"]}));
    assert_eq!(listed[1]["name"], NAME);
    assert!(listed[1]["added_at"].is_u64(), "{listed}");

    let friend = native_auth(&host, NAME).await?;
    assert_eq!(session(&host, &friend).await?.1, json!({"name":NAME}));
    assert_eq!(people(&host, &friend).await?.0, StatusCode::FORBIDDEN);
    assert_eq!(
        add(&host, &friend, "other").await?.0,
        StatusCode::FORBIDDEN
    );
    let mut stream = host
        .client
        .get(host.url("/api/live/changes"))
        .bearer_auth(&friend)
        .send()
        .await?;
    assert_eq!(stream.status(), StatusCode::OK);

    assert_eq!(add(&host, &admin, NAME).await?.0, StatusCode::CONFLICT);
    assert_eq!(remove(&host, &admin, "nobody").await?, StatusCode::NOT_FOUND);
    assert_eq!(remove(&host, &admin, ADMIN).await?, StatusCode::CONFLICT);
    assert_eq!(remove(&host, &admin, NAME).await?, StatusCode::OK);
    assert_eq!(session(&host, &friend).await?.0, StatusCode::UNAUTHORIZED);
    let ended = async { while let Ok(Some(_)) = stream.chunk().await {} };
    tokio::time::timeout(std::time::Duration::from_secs(5), ended).await?;

    host.stop().await?;
    let host = fixture.start().await?;
    assert_eq!(session(&host, &friend).await?.0, StatusCode::UNAUTHORIZED);
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    assert_eq!(add(&host, &admin, NAME).await?.0, StatusCode::OK);
    assert_eq!(session(&host, &friend).await?.0, StatusCode::UNAUTHORIZED);
    Ok(())
}

#[tokio::test]
async fn the_admin_sets_a_new_password_for_somebody() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let fixture = HostedFixture::cloud(root.path()).await?;
    let host = fixture.start().await?;
    let friend = native_auth(&host, NAME).await?;
    let admin = native_auth(&host, ADMIN).await?;
    let set = async |token: &str, name: &str, password: &str| {
        let path = format!("/api/admin/people/{name}/password");
        let body = json!({"password":password});
        let answer = host.api_json(Method::PUT, &path, token, Some(&body)).await?;
        anyhow::Ok(answer.0)
    };
    assert_eq!(set(&friend, ADMIN, "taken-over-now").await?, StatusCode::FORBIDDEN);
    assert_eq!(set(&admin, NAME, "short").await?, StatusCode::BAD_REQUEST);
    assert_eq!(set(&admin, "nobody", "long-enough-now").await?, StatusCode::NOT_FOUND);
    assert_eq!(session(&host, &friend).await?.0, StatusCode::OK);
    assert_eq!(set(&admin, NAME, "long-enough-now").await?, StatusCode::NO_CONTENT);
    assert_eq!(session(&host, &friend).await?.0, StatusCode::UNAUTHORIZED);
    let signed_in = post_sign_in(&host, NAME, "long-enough-now", &[]).await?;
    assert_eq!(signed_in.status, StatusCode::OK);
    Ok(())
}

async fn log_texts(host: &HostedHost, token: &str, query: &str) -> anyhow::Result<Vec<String>> {
    let path = format!("/api/admin/log{query}");
    let (status, entries) = host.api_json(Method::GET, &path, token, None).await?;
    anyhow::ensure!(status == StatusCode::OK, "{status} {entries}");
    let entries = entries.as_array().cloned().unwrap_or_default();
    Ok(entries
        .iter()
        .map(|entry| entry["text"].as_str().unwrap_or_default().to_owned())
        .collect())
}

#[tokio::test]
async fn the_admin_reads_what_happened_on_the_server() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let fixture = HostedFixture::cloud(root.path()).await?;
    let host = fixture.start().await?;
    let friend = native_auth(&host, NAME).await?;
    post_sign_in(&host, NAME, "not-the-password", &[]).await?;
    post_sign_in(&host, "my-secret-typed-here", "x", &[]).await?;
    host.stop_as_an_operator().await?;
    let host = fixture.start().await?;
    assert_eq!(
        host.api_json(Method::GET, "/api/admin/log", &friend, None)
            .await?
            .0,
        StatusCode::FORBIDDEN
    );
    let admin = native_auth(&host, ADMIN).await?;
    let everything = log_texts(&host, &admin, "").await?.join("\n");
    for expected in [
        "started",
        "Server stopped",
        "Account allowed added",
        "allowed signed in from 127.0.0.1",
        "Wrong password for allowed",
        "Wrong password for an unknown name",
    ] {
        assert!(everything.contains(expected), "{expected}: {everything}");
    }
    assert!(!everything.contains("my-secret-typed-here"), "{everything}");
    let problems = log_texts(&host, &admin, "?problems=true").await?;
    assert_eq!(problems.len(), 3, "{problems:?}");
    let oldest = log_texts(&host, &admin, "?before=2").await?;
    assert_eq!(oldest.len(), 1, "{oldest:?}");
    Ok(())
}
