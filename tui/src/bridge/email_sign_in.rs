use std::time::Duration;

use anyhow::{anyhow, bail};
use reqwest::{Client, RequestBuilder, Response, StatusCode};
use rust_i18n::t;
use serde::Deserialize;
use serde_json::json;

use crate::strings::bridge;

#[derive(Deserialize)]
struct VerifyResponse {
    email: String,
    token: Option<String>,
}

pub(crate) struct SignedIn {
    pub email: String,
    pub token: String,
}

pub(crate) fn remote_client() -> reqwest::Result<Client> {
    Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(60))
        .build()
}

pub(crate) async fn request_code(client: &Client, origin: &str, email: &str) -> anyhow::Result<()> {
    let request = client
        .post(format!("{origin}/api/auth/otp/request"))
        .json(&json!({"email":email}));
    accepted(request, bridge::CLOUD_OTP_REQUEST_FAILED).await?;
    Ok(())
}

pub(crate) async fn exchange_code(
    client: &Client,
    origin: &str,
    email: &str,
    code: &str,
) -> anyhow::Result<SignedIn> {
    let request = client
        .post(format!("{origin}/api/auth/otp/verify"))
        .header("x-acpc-client", "native")
        .json(&json!({"email":email,"code":code}));
    let response = accepted(request, bridge::CLOUD_OTP_VERIFY_FAILED).await?;
    let verified: VerifyResponse = response.json().await?;
    let token = verified
        .token
        .ok_or_else(|| anyhow!(t!(bridge::CLOUD_NO_NATIVE_JWT).to_string()))?;
    Ok(SignedIn {
        email: verified.email,
        token,
    })
}

async fn accepted(request: RequestBuilder, failure: &str) -> anyhow::Result<Response> {
    let response = request.send().await.map_err(unreachable_host)?;
    match response.status() {
        status if status.is_success() => Ok(response),
        StatusCode::TOO_MANY_REQUESTS => bail!(response.text().await?),
        status => bail!(t!(failure, status = status).to_string()),
    }
}

fn unreachable_host(error: reqwest::Error) -> anyhow::Error {
    let error = anyhow::Error::from(error.without_url());
    anyhow!(t!(bridge::HOST_UNREACHABLE, cause = error.root_cause()).to_string())
}
