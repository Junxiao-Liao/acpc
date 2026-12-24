use std::time::Duration;

use reqwest::{Client, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use super::cloud_runtime::CloudHost;

#[derive(Clone, Copy)]
pub struct TurnRequest<'a> {
    pub chat: &'a str,
    pub token: &'a str,
    pub text: &'a str,
    pub after_seq: i64,
    pub request_id: Option<Uuid>,
    pub wait: Duration,
}

pub async fn post_turn(
    host: &CloudHost,
    request: TurnRequest<'_>,
) -> anyhow::Result<(StatusCode, Value)> {
    send_turn(&host.client, &host.base, request).await
}

pub fn spawn_post_turn(
    host: &CloudHost,
    request: TurnRequest<'_>,
) -> tokio::task::JoinHandle<anyhow::Result<(StatusCode, Value)>> {
    let client = host.client.clone();
    let base = host.base.clone();
    let chat = request.chat.to_owned();
    let token = request.token.to_owned();
    let text = request.text.to_owned();
    let TurnRequest {
        after_seq,
        request_id,
        wait,
        ..
    } = request;
    tokio::spawn(async move {
        let request = TurnRequest {
            chat: &chat,
            token: &token,
            text: &text,
            after_seq,
            request_id,
            wait,
        };
        send_turn(&client, &base, request).await
    })
}

async fn send_turn(
    client: &Client,
    base: &str,
    request: TurnRequest<'_>,
) -> anyhow::Result<(StatusCode, Value)> {
    let mut body = json!({"text":request.text,"after_seq":request.after_seq});
    if let Some(request_id) = request.request_id {
        body["request_id"] = json!(request_id);
    }
    let response = client
        .post(format!("{base}/api/cloud/chats/{}/prompts", request.chat))
        .bearer_auth(request.token)
        .json(&body)
        .timeout(request.wait)
        .send()
        .await?;
    let status = response.status();
    let text = response.text().await?;
    let value = serde_json::from_str(&text).unwrap_or(Value::String(text));
    Ok((status, value))
}
