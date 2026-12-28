use std::process::Stdio;

use acpc_e2e::db_fixtures::connect_to;
use acpc_e2e::hosted_support::{ADMIN, HostedFixture, HostedHost, NAME, native_auth, post_sign_in};
use acpc_e2e::resolve_acpc_host_bin;
use anyhow::Context;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

const OLD_SWITCH_TABLE: &str = "CREATE TABLE chat_switch_bindings (
    owner TEXT NOT NULL,
    chat_id TEXT NOT NULL,
    harness TEXT NOT NULL,
    model TEXT NOT NULL,
    native_session_id TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    PRIMARY KEY (owner, chat_id),
    FOREIGN KEY (owner, chat_id) REFERENCES chats (owner, id) ON DELETE CASCADE
)";

async fn hash_of(password: &str) -> anyhow::Result<String> {
    use tokio::io::AsyncWriteExt;

    let mut asking = tokio::process::Command::new(resolve_acpc_host_bin())
        .arg("--hash-password")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = asking.stdin.take().context("standard input")?;
    let answers = format!("short\n{password}\ndifferent-password\n{password}\n{password}\n");
    input.write_all(answers.as_bytes()).await?;
    drop(input);
    let output = asking.wait_with_output().await?;
    anyhow::ensure!(output.status.success(), "{output:?}");
    let said = String::from_utf8(output.stdout)?;
    let start = said.find("$argon2id$").context("a hash")?;
    Ok(said[start..].trim().to_owned())
}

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
async fn a_sign_in_outlives_a_restart_until_the_setup_sets_another_admin_password()
-> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let fixture = HostedFixture::auth(root.path()).await?;
    let host = fixture.start().await?;
    let admin = native_auth(&host, ADMIN).await?;
    let friend = native_auth(&host, NAME).await?;
    host.stop().await?;
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    let host = fixture.start().await?;
    assert_eq!(session_status(&host, &admin).await?, StatusCode::OK);
    host.stop().await?;
    let config = root.path().join("hosted-auth.json");
    let mut settings: Value = serde_json::from_slice(&std::fs::read(&config)?)?;
    settings["admin"]["password_hash"] = json!(hash_of("another-long-password").await?);
    std::fs::write(&config, serde_json::to_vec(&settings)?)?;
    let host = fixture.start().await?;
    assert_eq!(
        session_status(&host, &admin).await?,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(session_status(&host, &friend).await?, StatusCode::OK);
    let signed_in = post_sign_in(&host, ADMIN, "another-long-password", &[]).await?;
    assert_eq!(signed_in.status, StatusCode::OK);
    Ok(())
}

#[tokio::test]
async fn a_signed_out_sign_in_stays_ended_after_a_restart_of_an_older_database()
-> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let fixture = HostedFixture::cloud(root.path()).await?;
    let host = fixture.start().await?;
    let token = native_auth(&host, NAME).await?;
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
        let database = connect_to(&root.path().join("cloud.sqlite3")).await?;
        database.execute("DROP TABLE ended_sign_ins", ()).await?;
        database.execute(OLD_SWITCH_TABLE, ()).await?;
        database
            .execute(
                "INSERT INTO chat_switch_bindings SELECT owner, id, 'a', 'b', 'c', 1 FROM chats",
                (),
            )
            .await?;
        database.execute("PRAGMA user_version = 2", ()).await?;
    }
    let host = fixture.start().await?;
    let (status, chats) = host
        .api_json(Method::GET, "/api/cloud/chats", &token, None)
        .await?;
    assert_eq!((status, chats), (StatusCode::OK, json!([chat])));
    let other = native_auth(&host, NAME).await?;
    sign_out(&host, &token).await?;
    host.stop().await?;
    {
        let database = connect_to(&root.path().join("cloud.sqlite3")).await?;
        let mut left = database
            .query(
                "SELECT name FROM sqlite_schema WHERE name = 'chat_switch_bindings'",
                (),
            )
            .await?;
        assert!(left.next().is_none());
    }
    let host = fixture.start().await?;
    assert_eq!(
        session_status(&host, &token).await?,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(session_status(&host, &other).await?, StatusCode::OK);
    Ok(())
}
