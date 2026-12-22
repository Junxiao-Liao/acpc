use std::io::{self, BufRead, Write};
use std::time::Duration;

use anyhow::{anyhow, ensure};
use reqwest::Client;
use rust_i18n::t;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::strings::bridge;

#[derive(Deserialize)]
struct VerifyResponse {
    email: String,
    token: Option<String>,
}

#[derive(Deserialize)]
struct ProjectItem {
    id: Uuid,
    title: String,
}

#[derive(Deserialize)]
struct ChatItem {
    id: Uuid,
    project_id: Option<Uuid>,
    title: String,
}

pub async fn run_remote_cloud(origin: &str, existing_token: Option<String>) -> anyhow::Result<()> {
    let origin = validate_origin(origin)?;
    let client = Client::builder().timeout(Duration::from_secs(30)).build()?;
    let token = match existing_token {
        Some(token) if !token.trim().is_empty() => token,
        _ => sign_in_otp(&client, &origin).await?,
    };
    println!("{}", t!(bridge::CLOUD_CONNECTED, origin = origin));
    println!("{}", t!(bridge::CLOUD_COMMANDS_HINT));
    let mut active_chat: Option<(Uuid, i64)> = None;
    let stdin = io::stdin();
    for line in stdin.lock().lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed == "/projects" {
            let items: Vec<ProjectItem> =
                authed_get(&client, &origin, "/api/cloud/projects", &token).await?;
            for item in items {
                println!(
                    "{}",
                    t!(bridge::CLOUD_PROJECT_LINE, id = item.id, title = item.title)
                );
            }
            continue;
        }
        if trimmed == "/chats" {
            let items: Vec<ChatItem> =
                authed_get(&client, &origin, "/api/cloud/chats", &token).await?;
            for item in items {
                let project = item
                    .project_id
                    .map(|id| t!(bridge::CLOUD_PROJECT_SUFFIX, id = id).into_owned())
                    .unwrap_or_default();
                println!(
                    "{}",
                    t!(
                        bridge::CLOUD_CHAT_LINE,
                        id = item.id,
                        title = item.title,
                        project = project
                    )
                );
            }
            continue;
        }
        if let Some(title) = trimmed.strip_prefix("/new-project ") {
            let created: ProjectItem = authed_post(
                &client,
                &origin,
                "/api/cloud/projects",
                &token,
                json!({"title":title.trim(),"instructions":""}),
            )
            .await?;
            println!(
                "{}",
                t!(
                    bridge::CLOUD_PROJECT_CREATED,
                    id = created.id,
                    title = created.title
                )
            );
            continue;
        }
        if let Some(title) = trimmed.strip_prefix("/new-chat ") {
            let created: ChatItem = authed_post(
                &client,
                &origin,
                "/api/cloud/chats",
                &token,
                json!({"title":title.trim(),"project_id":null}),
            )
            .await?;
            active_chat = Some((created.id, 0));
            println!(
                "{}",
                t!(
                    bridge::CLOUD_CHAT_CREATED,
                    id = created.id,
                    title = created.title
                )
            );
            continue;
        }
        if let Some(id_text) = trimmed.strip_prefix("/open ") {
            let chat_id = Uuid::parse_str(id_text.trim())?;
            let path = format!("/api/cloud/chats/{chat_id}/events?after_seq=0");
            let events: Vec<Value> = authed_get(&client, &origin, &path, &token).await?;
            let mut last_seq = 0i64;
            for event in &events {
                if let Some(seq) = event.get("seq").and_then(Value::as_i64) {
                    last_seq = last_seq.max(seq);
                }
                print_cloud_event(event);
            }
            active_chat = Some((chat_id, last_seq));
            println!(
                "{}",
                t!(bridge::CLOUD_CHAT_OPENED, id = chat_id, seq = last_seq)
            );
            continue;
        }
        if let Some((chat_id, ref mut seq)) = active_chat {
            let path = format!("/api/cloud/chats/{chat_id}/prompts");
            let events: Vec<Value> = authed_post(
                &client,
                &origin,
                &path,
                &token,
                json!({"text":trimmed,"after_seq":*seq}),
            )
            .await?;
            for event in &events {
                if let Some(next_seq) = event.get("seq").and_then(Value::as_i64) {
                    *seq = (*seq).max(next_seq);
                }
                print_cloud_event(event);
            }
        } else {
            eprintln!("{}", t!(bridge::CLOUD_OPEN_CHAT_FIRST));
        }
    }
    Ok(())
}

pub fn validate_origin(origin: &str) -> anyhow::Result<String> {
    let trimmed = origin.trim().trim_end_matches('/');
    ensure!(
        trimmed.starts_with("https://") || trimmed.starts_with("http://127.0.0.1:"),
        t!(bridge::CLOUD_INVALID_REMOTE_HOST).to_string()
    );
    Ok(trimmed.to_owned())
}

async fn sign_in_otp(client: &Client, origin: &str) -> anyhow::Result<String> {
    print!("{}", t!(bridge::CLOUD_EMAIL_PROMPT));
    io::stdout().flush()?;
    let mut email = String::new();
    io::stdin().read_line(&mut email)?;
    let email = email.trim().to_owned();
    ensure!(
        !email.is_empty(),
        t!(bridge::CLOUD_EMAIL_REQUIRED).to_string()
    );
    let response = client
        .post(format!("{origin}/api/auth/otp/request"))
        .json(&json!({"email":email}))
        .send()
        .await?;
    ensure!(
        response.status().is_success(),
        t!(bridge::CLOUD_OTP_REQUEST_FAILED, status = response.status()).to_string()
    );
    print!("{}", t!(bridge::CLOUD_CODE_PROMPT));
    io::stdout().flush()?;
    let mut code = String::new();
    io::stdin().read_line(&mut code)?;
    let code = code.trim().to_owned();
    let response = client
        .post(format!("{origin}/api/auth/otp/verify"))
        .header("x-acpc-client", "native")
        .json(&json!({"email":email,"code":code}))
        .send()
        .await?;
    ensure!(
        response.status().is_success(),
        t!(bridge::CLOUD_OTP_VERIFY_FAILED, status = response.status()).to_string()
    );
    let verified: VerifyResponse = response.json().await?;
    eprintln!("{}", t!(bridge::CLOUD_SIGNED_IN, email = verified.email));
    verified
        .token
        .ok_or_else(|| anyhow!(t!(bridge::CLOUD_NO_NATIVE_JWT).to_string()))
}

async fn authed_get<T: serde::de::DeserializeOwned>(
    client: &Client,
    origin: &str,
    path: &str,
    token: &str,
) -> anyhow::Result<T> {
    let response = client
        .get(format!("{origin}{path}"))
        .bearer_auth(token)
        .send()
        .await?;
    ensure!(
        response.status().is_success(),
        t!(bridge::CLOUD_REQUEST_FAILED, status = response.status()).to_string()
    );
    Ok(response.json().await?)
}

async fn authed_post<T: serde::de::DeserializeOwned>(
    client: &Client,
    origin: &str,
    path: &str,
    token: &str,
    body: Value,
) -> anyhow::Result<T> {
    let response = client
        .post(format!("{origin}{path}"))
        .bearer_auth(token)
        .json(&body)
        .send()
        .await?;
    ensure!(
        response.status().is_success(),
        t!(bridge::CLOUD_REQUEST_FAILED, status = response.status()).to_string()
    );
    Ok(response.json().await?)
}

fn print_cloud_event(event: &Value) {
    match event.get("kind").and_then(Value::as_str) {
        Some("prompt_submitted") => {
            if let Some(text) = event.get("text").and_then(Value::as_str) {
                println!("> {text}");
            }
        }
        Some("agent_update") => {
            if let Some(text) = event
                .get("update")
                .and_then(|value| value.get("content"))
                .and_then(|value| value.get("text"))
                .and_then(Value::as_str)
            {
                println!("{text}");
            }
        }
        _ => {}
    }
}
