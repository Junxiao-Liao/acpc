use std::time::Duration;

use reqwest::{Client, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use super::cloud_runtime::CloudHost;

pub async fn post_turn(
    host: &CloudHost,
    chat: &str,
    token: &str,
    text: &str,
    after_seq: i64,
    request_id: Option<Uuid>,
    wait: Duration,
) -> anyhow::Result<(StatusCode, Value)> {
    post_turn_endpoint(
        TurnTransport {
            client: &host.client,
            base: &host.base,
        },
        chat,
        token,
        text,
        after_seq,
        request_id,
        wait,
    )
    .await
}

pub fn spawn_post_turn(
    host: &CloudHost,
    chat: &str,
    token: &str,
    text: &str,
    after_seq: i64,
    request_id: Option<Uuid>,
    wait: Duration,
) -> tokio::task::JoinHandle<anyhow::Result<(StatusCode, Value)>> {
    let client = host.client.clone();
    let base = host.base.clone();
    let chat = chat.to_owned();
    let token = token.to_owned();
    let text = text.to_owned();
    tokio::spawn(async move {
        post_turn_endpoint(
            TurnTransport {
                client: &client,
                base: &base,
            },
            &chat,
            &token,
            &text,
            after_seq,
            request_id,
            wait,
        )
        .await
    })
}

struct TurnTransport<'a> {
    client: &'a Client,
    base: &'a str,
}

async fn post_turn_endpoint(
    transport: TurnTransport<'_>,
    chat: &str,
    token: &str,
    text: &str,
    after_seq: i64,
    request_id: Option<Uuid>,
    wait: Duration,
) -> anyhow::Result<(StatusCode, Value)> {
    let mut body = json!({"text":text,"after_seq":after_seq});
    if let Some(request_id) = request_id {
        body["request_id"] = json!(request_id);
    }
    let response = transport
        .client
        .post(format!("{}/api/cloud/chats/{chat}/prompts", transport.base))
        .bearer_auth(token)
        .json(&body)
        .timeout(wait)
        .send()
        .await?;
    let status = response.status();
    let text = response.text().await?;
    let value = serde_json::from_str(&text).unwrap_or(Value::String(text));
    Ok((status, value))
}
