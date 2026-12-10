use std::io::{self, BufRead, Write};
use std::time::Duration;

use anyhow::{anyhow, ensure};
use reqwest::Client;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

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
    println!("Connected to {origin}");
    println!(
        "Commands: /projects, /chats, /new-project <title>, /new-chat <title>, /open <chat-id>, /quit"
    );
    let mut active_chat: Option<(Uuid, i64)> = None;
    let stdin = io::stdin();
    for line in stdin.lock().lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed == "/quit" {
            break;
        }
        if trimmed == "/projects" {
            let items: Vec<ProjectItem> =
                authed_get(&client, &origin, "/api/cloud/projects", &token).await?;
            for item in items {
                println!("project {}  {}", item.id, item.title);
            }
            continue;
        }
        if trimmed == "/chats" {
            let items: Vec<ChatItem> =
                authed_get(&client, &origin, "/api/cloud/chats", &token).await?;
            for item in items {
                let project = item
                    .project_id
                    .map(|id| format!(" project={id}"))
                    .unwrap_or_default();
                println!("chat {}  {}{}", item.id, item.title, project);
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
            println!("Created project {} ({})", created.id, created.title);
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
            println!("Opened chat {} ({})", created.id, created.title);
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
            println!("Opened chat {chat_id} at seq {last_seq}");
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
            eprintln!("Open a chat first with /open <chat-id> or /new-chat <title>.");
        }
    }
    Ok(())
}

pub fn validate_origin(origin: &str) -> anyhow::Result<String> {
    let trimmed = origin.trim().trim_end_matches('/');
    ensure!(
        trimmed.starts_with("https://") || trimmed.starts_with("http://127.0.0.1:"),
        "remote host must use https:// (or loopback http://127.0.0.1:<port> for local checks)"
    );
    Ok(trimmed.to_owned())
}

async fn sign_in_otp(client: &Client, origin: &str) -> anyhow::Result<String> {
    print!("Email: ");
    io::stdout().flush()?;
    let mut email = String::new();
    io::stdin().read_line(&mut email)?;
    let email = email.trim().to_owned();
    ensure!(!email.is_empty(), "email is required");
    let response = client
        .post(format!("{origin}/api/auth/otp/request"))
        .json(&json!({"email":email}))
        .send()
        .await?;
    ensure!(
        response.status().is_success(),
        "OTP request failed ({})",
        response.status()
    );
    print!("6-digit code: ");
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
        "OTP verification failed ({})",
        response.status()
    );
    let verified: VerifyResponse = response.json().await?;
    eprintln!("Signed in as {}", verified.email);
    verified
        .token
        .ok_or_else(|| anyhow!("host did not issue a native JWT"))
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
        "remote request failed ({})",
        response.status()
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
        "remote request failed ({})",
        response.status()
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
