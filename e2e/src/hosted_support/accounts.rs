use std::path::Path;

use anyhow::{Context, ensure};
use reqwest::header::HOST;
use reqwest::{Client, StatusCode};
use serde_json::{Value, json};

use super::HOSTNAME;

pub const ADMIN: &str = "admin";
pub const NAME: &str = "allowed";
pub const SECOND_NAME: &str = "second";
pub const PASSWORD: &str = "fixture-password";
pub const PASSWORD_HASH: &str = "$argon2id$v=19$m=19456,t=2,p=1$AVIK2h8o1W+EFoWPNdfwNQ$IQEFCa0j253+ShMa1XSE9AMzRng9Jd7fYrCotNhxWWY";

pub fn auth_settings(admin: &str, cloud_database: Option<&Path>) -> Value {
    json!({
        "public_origin":super::ORIGIN,
        "admin":{"name":admin,"password_hash":PASSWORD_HASH},
        "signing_key_env":"ACPC_E2E_SIGNING_KEY",
        "cloud_database":cloud_database,
    })
}

async fn token_of(client: &Client, base: &str, name: &str) -> anyhow::Result<Option<String>> {
    let response = client
        .post(format!("{base}/api/auth/sign-in"))
        .header(HOST, HOSTNAME)
        .header("X-ACPC-Client", "native")
        .json(&json!({"name":name,"password":PASSWORD}))
        .send()
        .await?;
    if response.status() == StatusCode::UNAUTHORIZED {
        return Ok(None);
    }
    ensure!(
        response.status() == StatusCode::OK,
        "sign-in answered {}",
        response.status()
    );
    let body: Value = response.json().await?;
    ensure!(body["name"] == name, "unexpected identity: {body}");
    let token = body["token"].as_str().filter(|token| !token.is_empty());
    Ok(Some(token.context("missing native token")?.to_owned()))
}

pub async fn sign_in_at(client: &Client, base: &str, name: &str) -> anyhow::Result<String> {
    if let Some(token) = token_of(client, base, name).await? {
        return Ok(token);
    }
    let admin = token_of(client, base, ADMIN)
        .await?
        .context("the admin cannot sign in")?;
    let added = client
        .post(format!("{base}/api/admin/people"))
        .header(HOST, HOSTNAME)
        .bearer_auth(admin)
        .json(&json!({"name":name,"password":PASSWORD}))
        .send()
        .await?;
    ensure!(
        added.status() == StatusCode::OK,
        "{name} not added: {}",
        added.status()
    );
    token_of(client, base, name)
        .await?
        .context("a new account cannot sign in")
}
