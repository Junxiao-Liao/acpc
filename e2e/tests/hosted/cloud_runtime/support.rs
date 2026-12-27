pub use acpc_e2e::db_fixtures::connect_to;
pub use acpc_e2e::hosted_support::cloud_runtime::{
    CloudFixture, CloudHost, SseReader, TurnRequest, answer_text, attempt, current_head, events,
    leave_room_for_agents, native_login, post_turn, read_jsonl, read_text_or_empty,
    spawn_post_turn, wait_attempt_finished, write_runtime_fixture,
};
pub use acpc_e2e::hosted_support::{EMAIL, SECOND_EMAIL, cloud_enabled};
pub use acpc_e2e::resolve_acpc_host_bin;
pub use anyhow::{Context, ensure};
pub use reqwest::{Method, StatusCode};
pub use serde_json::{Value, json};
pub use std::collections::BTreeSet;
pub use std::path::PathBuf;
pub use std::time::Duration;
pub use tempfile::TempDir;
pub use tokio::io::{AsyncReadExt, AsyncWriteExt};
pub use tokio::task::JoinHandle;
pub use tokio::time::{Instant, timeout};
pub use uuid::Uuid;
pub const TURN_TIMEOUT: Duration = Duration::from_secs(15);
pub const LONG_TURN_TIMEOUT: Duration = Duration::from_secs(60);
pub const SSE_WINDOW: Duration = Duration::from_secs(6);
pub struct CloudBoot {
    pub directory: TempDir,
    pub runtime_dir: PathBuf,
    pub runtime: PathBuf,
    pub fixture: CloudFixture,
    pub host: CloudHost,
    pub token: String,
}
pub async fn boot_cloud(targets: bool, tiny: bool) -> anyhow::Result<CloudBoot> {
    let directory = acpc_e2e::temporary_folder()?;
    let runtime_dir = directory.path().join("runtime");
    let runtime = write_runtime_fixture(&runtime_dir, targets, tiny)?;
    boot_with(directory, runtime_dir, runtime).await
}

pub async fn boot_cloud_with_room_for(agents: u64) -> anyhow::Result<CloudBoot> {
    let directory = acpc_e2e::temporary_folder()?;
    let runtime_dir = directory.path().join("runtime");
    let runtime = write_runtime_fixture(&runtime_dir, true, false)?;
    leave_room_for_agents(&runtime, agents)?;
    boot_with(directory, runtime_dir, runtime).await
}

async fn boot_with(
    directory: tempfile::TempDir,
    runtime_dir: std::path::PathBuf,
    runtime: std::path::PathBuf,
) -> anyhow::Result<CloudBoot> {
    let mut fixture = CloudFixture::open(directory.path()).await?;
    let host = fixture.start(&runtime).await?;
    let token = native_login(&host, &mut fixture.smtp, EMAIL).await?;
    Ok(CloudBoot {
        directory,
        runtime_dir,
        runtime,
        fixture,
        host,
        token,
    })
}
pub async fn create_project(host: &CloudHost, token: &str, body: Value) -> anyhow::Result<Value> {
    let (status, project) = host
        .api_json(Method::POST, "/api/cloud/projects", token, Some(&body))
        .await?;
    ensure!(
        status == StatusCode::CREATED,
        "project create rejected: {status} {project}"
    );
    Ok(project)
}
pub async fn create_chat(host: &CloudHost, token: &str, body: Value) -> anyhow::Result<Value> {
    let (status, chat) = host
        .api_json(Method::POST, "/api/cloud/chats", token, Some(&body))
        .await?;
    ensure!(
        status == StatusCode::CREATED,
        "chat create rejected: {status} {chat}"
    );
    Ok(chat)
}
pub fn id_text(value: &Value) -> anyhow::Result<String> {
    value
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .context("response id missing")
}
pub fn turn_len(turn: &Value) -> i64 {
    turn.as_array().map_or(0, Vec::len) as i64
}
pub async fn wait_attempt_visible(
    host: &CloudHost,
    chat: &str,
    token: &str,
    request_id: Uuid,
    statuses: &[&str],
) -> anyhow::Result<Value> {
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        if let Ok((status, body)) = attempt(host, chat, token, request_id).await
            && status == StatusCode::OK
            && body
                .get("status")
                .and_then(Value::as_str)
                .is_some_and(|status| statuses.contains(&status))
        {
            return Ok(body);
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    anyhow::bail!("active attempt did not become visible")
}
pub async fn expect_sse_data(
    reader: &mut SseReader,
    event: &str,
    window: Duration,
) -> anyhow::Result<Value> {
    let frame = reader
        .next_event(window)
        .await?
        .context("SSE closed before expected event")?;
    ensure!(
        frame.event == event,
        "unexpected SSE event {} while expecting {event}",
        frame.event
    );
    Ok(frame.data)
}
pub async fn finish_post(
    handle: JoinHandle<anyhow::Result<(StatusCode, Value)>>,
) -> anyhow::Result<(StatusCode, Value)> {
    timeout(Duration::from_secs(15), handle)
        .await
        .context("posted turn did not finish")??
}
pub async fn send_raw_prompt(
    host: &CloudHost,
    chat: &str,
    token: &str,
    text: &str,
    after_seq: i64,
    request_id: Uuid,
) -> anyhow::Result<tokio::net::TcpStream> {
    let body = serde_json::to_vec(&json!({
        "text":text,
        "after_seq":after_seq,
        "request_id":request_id,
    }))?;
    let head = format!(
        "POST /api/cloud/chats/{chat}/prompts HTTP/1.1\r\nHost: acpc.example.test\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let mut stream = tokio::net::TcpStream::connect(host.address()).await?;
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(&body).await?;
    stream.flush().await?;
    Ok(stream)
}
