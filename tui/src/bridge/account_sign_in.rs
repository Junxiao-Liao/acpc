use std::time::Duration;

use anyhow::{anyhow, bail};
use reqwest::{Client, StatusCode};
use rust_i18n::t;
use serde::Deserialize;
use serde_json::json;

use crate::strings::bridge;

#[derive(Deserialize)]
struct SignInResponse {
    name: String,
    token: Option<String>,
}

pub(crate) struct SignedIn {
    pub name: String,
    pub token: String,
}

pub(crate) fn remote_client() -> reqwest::Result<Client> {
    Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(60))
        .build()
}

pub(crate) async fn sign_in(
    client: &Client,
    origin: &str,
    name: &str,
    password: &str,
) -> anyhow::Result<SignedIn> {
    let response = client
        .post(format!("{origin}/api/auth/sign-in"))
        .header("x-acpc-client", "native")
        .json(&json!({"name":name,"password":password}))
        .send()
        .await
        .map_err(unreachable_host)?;
    match response.status() {
        status if status.is_success() => {}
        StatusCode::UNAUTHORIZED => bail!(t!(bridge::WRONG_NAME_OR_PASSWORD).to_string()),
        StatusCode::TOO_MANY_REQUESTS => bail!(response.text().await?),
        status => bail!(t!(bridge::CLOUD_REQUEST_FAILED, status = status).to_string()),
    }
    let answer: SignInResponse = response.json().await?;
    let token = answer
        .token
        .ok_or_else(|| anyhow!(t!(bridge::CLOUD_NO_NATIVE_JWT).to_string()))?;
    Ok(SignedIn {
        name: answer.name,
        token,
    })
}

fn unreachable_host(error: reqwest::Error) -> anyhow::Error {
    let error = anyhow::Error::from(error.without_url());
    anyhow!(t!(bridge::SERVER_UNREACHABLE, cause = error.root_cause()).to_string())
}
