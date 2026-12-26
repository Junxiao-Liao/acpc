use std::time::{Duration, Instant};

use anyhow::{Context, ensure};
use reqwest::{Client, RequestBuilder, StatusCode};
use serde_json::{Value, json};
use tokio::time::sleep;
use uuid::Uuid;

use super::cloud_runtime::CloudHost;

const TIME_BETWEEN_LOOKS: Duration = Duration::from_millis(30);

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
    let chat = format!("{base}/api/cloud/chats/{}", request.chat);
    let send = async |builder: RequestBuilder| -> anyhow::Result<(StatusCode, Value)> {
        let response = builder.bearer_auth(request.token).send().await?;
        let status = response.status();
        let text = response.text().await?;
        let value = serde_json::from_str(&text).unwrap_or(Value::String(text));
        Ok((status, value))
    };
    let (status, mut attempt) = send(client.post(format!("{chat}/prompts")).json(&body)).await?;
    if status != StatusCode::ACCEPTED {
        return Ok((status, attempt));
    }
    let request_id = attempt["request_id"].as_str().context("request id")?;
    let attempt_url = format!("{chat}/attempt?request_id={request_id}");
    let deadline = Instant::now() + request.wait;
    while !is_attempt_finished(&attempt) {
        ensure!(Instant::now() < deadline, "turn did not finish: {attempt}");
        sleep(TIME_BETWEEN_LOOKS).await;
        let (status, now) = send(client.get(&attempt_url)).await?;
        ensure!(status == StatusCode::OK, "attempt: {status} {now}");
        attempt = now;
    }
    if attempt["status"] != "saved" {
        return Ok((StatusCode::BAD_GATEWAY, attempt));
    }
    let head = attempt["head"].as_i64().context("attempt head")?;
    let mut events = Vec::new();
    let mut seq = request.after_seq;
    while seq < head {
        let (status, page) = send(client.get(format!("{chat}/events?after_seq={seq}"))).await?;
        ensure!(status == StatusCode::OK, "events: {status} {page}");
        let page = page.as_array().context("events were not an array")?;
        let fresh = page
            .iter()
            .filter(|event| event["seq"].as_i64().is_some_and(|seq| seq <= head));
        events.extend(fresh.cloned());
        seq = page
            .last()
            .and_then(|event| event["seq"].as_i64())
            .context("events ended before the head of the turn")?;
    }
    Ok((StatusCode::OK, Value::Array(events)))
}

pub fn is_attempt_finished(attempt: &Value) -> bool {
    matches!(
        attempt["status"].as_str(),
        Some("saved" | "failed" | "cancelled" | "unknown")
    )
}
