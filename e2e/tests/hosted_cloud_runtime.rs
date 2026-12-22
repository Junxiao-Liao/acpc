mod hosted_support;

#[path = "hosted_support/cloud_runtime.rs"]
mod cloud_runtime;

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;

use acpc_e2e::resolve_acpc_host_bin;
use anyhow::{Context, ensure};
use cloud_runtime::{
    CloudFixture, CloudHost, SseReader, answer_text, attempt, connect_cloud_database, current_head,
    events, native_login, post_turn, read_jsonl, read_text_or_empty, spawn_post_turn,
    wait_attempt_finished, write_runtime_fixture,
};
use hosted_support::{EMAIL, SECOND_EMAIL};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::AsyncWriteExt;
use tokio::task::JoinHandle;
use tokio::time::{Instant, timeout};
use uuid::Uuid;

const TURN_TIMEOUT: Duration = Duration::from_secs(15);
const LONG_TURN_TIMEOUT: Duration = Duration::from_secs(60);
const SSE_WINDOW: Duration = Duration::from_secs(6);

struct CloudBoot {
    directory: TempDir,
    runtime_dir: PathBuf,
    runtime: PathBuf,
    fixture: CloudFixture,
    host: CloudHost,
    token: String,
}

fn cloud_enabled() -> bool {
    if std::env::var("ACPC_E2E_CLOUD_CATALOG").ok().as_deref() == Some("1") {
        return true;
    }
    eprintln!("skipping cloud catalog test: ACPC_E2E_CLOUD_CATALOG is not 1");
    false
}

async fn boot_cloud(targets: bool, tiny: bool) -> anyhow::Result<CloudBoot> {
    let directory = tempfile::tempdir()?;
    let runtime_dir = directory.path().join("runtime");
    let runtime = write_runtime_fixture(&runtime_dir, targets, tiny)?;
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

async fn create_project(host: &CloudHost, token: &str, body: Value) -> anyhow::Result<Value> {
    let (status, project) = host
        .api_json(Method::POST, "/api/cloud/projects", token, Some(&body))
        .await?;
    ensure!(
        status == StatusCode::CREATED,
        "project create rejected: {status} {project}"
    );
    Ok(project)
}

async fn create_chat(host: &CloudHost, token: &str, body: Value) -> anyhow::Result<Value> {
    let (status, chat) = host
        .api_json(Method::POST, "/api/cloud/chats", token, Some(&body))
        .await?;
    ensure!(
        status == StatusCode::CREATED,
        "chat create rejected: {status} {chat}"
    );
    Ok(chat)
}

fn id_text(value: &Value) -> anyhow::Result<String> {
    value
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .context("response id missing")
}

async fn submit_turn(
    host: &CloudHost,
    chat: &str,
    token: &str,
    text: &str,
    after_seq: i64,
) -> anyhow::Result<Value> {
    let (status, turn) = post_turn(host, chat, token, text, after_seq, None, TURN_TIMEOUT).await?;
    ensure!(status == StatusCode::OK, "turn rejected: {status} {turn}");
    ensure!(turn.is_array(), "turn response was not an array");
    Ok(turn)
}

fn turn_len(turn: &Value) -> i64 {
    turn.as_array().map_or(0, Vec::len) as i64
}

fn json_truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(value)) => {
            value.as_i64() != Some(0) && value.as_u64() != Some(0) && value.as_f64() != Some(0.0)
        }
        Some(Value::String(value)) => !value.is_empty(),
        Some(Value::Array(value)) => !value.is_empty(),
        Some(Value::Object(value)) => !value.is_empty(),
    }
}

async fn wait_attempt_visible(
    host: &CloudHost,
    chat: &str,
    token: &str,
    request_id: Uuid,
    statuses: &[&str],
) -> anyhow::Result<Value> {
    let deadline = Instant::now() + Duration::from_secs(5);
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

async fn expect_sse_data(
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

async fn finish_post(
    handle: JoinHandle<anyhow::Result<(StatusCode, Value)>>,
) -> anyhow::Result<(StatusCode, Value)> {
    timeout(Duration::from_secs(15), handle)
        .await
        .context("posted turn did not finish")??
}

async fn send_raw_prompt(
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

#[tokio::test]
async fn hosted_runtime_probe_reports_ready() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let runtime = write_runtime_fixture(&root.path().join("runtime"), true, false)?;
    let output = timeout(
        Duration::from_secs(15),
        tokio::process::Command::new(resolve_acpc_host_bin())
            .arg("--check-hosted-runtime")
            .arg(&runtime)
            .output(),
    )
    .await??;
    ensure!(
        output.status.success(),
        "hosted runtime probe failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    ensure!(
        output.stdout == b"Hosted runtime ready\n",
        "unexpected probe stdout {:?}",
        String::from_utf8_lossy(&output.stdout)
    );
    Ok(())
}

#[tokio::test]
async fn cloud_project_default_validation() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let boot = boot_cloud(true, false).await?;
    let host = &boot.host;
    let token = &boot.token;
    let (status, invalid_project) = host
        .api_json(
            Method::POST,
            "/api/cloud/projects",
            token,
            Some(&json!({"title":"invalid defaults","default_harness":"alpha","default_model":"beta-deep"})),
        )
        .await?;
    ensure!(status == StatusCode::CONFLICT, "{status} {invalid_project}");
    let (status, project) = host
        .api_json(
            Method::POST,
            "/api/cloud/projects",
            token,
            Some(&json!({"title":"validation project"})),
        )
        .await?;
    ensure!(status == StatusCode::CREATED, "{status} {project}");
    let project_id = id_text(&project)?;
    let (status, invalid_patch) = host
        .api_json(
            Method::PATCH,
            &format!("/api/cloud/projects/{project_id}"),
            token,
            Some(&json!({"default_model":"beta-deep"})),
        )
        .await?;
    ensure!(status == StatusCode::CONFLICT, "{status} {invalid_patch}");
    let (status, response) = host
        .api_json(
            Method::PATCH,
            &format!("/api/cloud/projects/{project_id}"),
            token,
            Some(&json!({"default_model":"alpha-fast"})),
        )
        .await?;
    ensure!(
        status == StatusCode::OK && response.get("default_model") == Some(&json!("alpha-fast")),
        "{status} {response}"
    );
    let (status, response) = host
        .api_json(
            Method::PATCH,
            &format!("/api/cloud/projects/{project_id}"),
            token,
            Some(&json!({"default_harness":"beta"})),
        )
        .await?;
    ensure!(status == StatusCode::CONFLICT, "{status} {response}");
    let (status, projects) = host
        .api_json(Method::GET, "/api/cloud/projects", token, None)
        .await?;
    ensure!(status == StatusCode::OK, "{status} {projects}");
    let unchanged = projects
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("id") == Some(&json!(project_id)))
        })
        .context("validation project missing")?;
    ensure!(
        unchanged.get("default_harness").is_none_or(Value::is_null),
        "conflicting PATCH changed default harness: {unchanged}"
    );
    Ok(())
}

#[tokio::test]
async fn cloud_chat_creation_is_idempotent_per_owner() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let mut boot = boot_cloud(true, false).await?;
    let host = &boot.host;
    let token = boot.token.clone();
    let project = create_project(host, &token, json!({"title":"main project"})).await?;
    let project_id = id_text(&project)?;
    let requested = Uuid::new_v4().to_string();
    let create_body = json!({"id":requested,"title":"idempotent chat","project_id":project_id});
    let first = create_chat(host, &token, create_body.clone()).await?;
    ensure!(first.get("id") != Some(&json!(requested)), "{first}");
    let retry = create_chat(host, &token, create_body.clone()).await?;
    ensure!(retry.get("id") == first.get("id"), "{retry} != {first}");
    let mut mismatched = create_body.clone();
    mismatched["title"] = json!("different title");
    let (status, response) = host
        .api_json(Method::POST, "/api/cloud/chats", &token, Some(&mismatched))
        .await?;
    ensure!(status == StatusCode::CONFLICT, "{status} {response}");
    let foreign_token = native_login(host, &mut boot.fixture.smtp, SECOND_EMAIL).await?;
    let foreign_project =
        create_project(host, &foreign_token, json!({"title":"foreign project"})).await?;
    let foreign_create = json!({
        "id":requested,
        "title":"idempotent chat",
        "project_id":id_text(&foreign_project)?,
    });
    let foreign_first = create_chat(host, &foreign_token, foreign_create.clone()).await?;
    ensure!(
        foreign_first.get("id") != Some(&json!(requested))
            && foreign_first.get("id") != first.get("id"),
        "{foreign_first}"
    );
    let foreign_retry = create_chat(host, &foreign_token, foreign_create).await?;
    ensure!(
        foreign_retry.get("id") == foreign_first.get("id"),
        "{foreign_retry} != {foreign_first}"
    );
    let first_id = id_text(&first)?;
    let (status, chats) = host
        .api_json(Method::GET, "/api/cloud/chats", &token, None)
        .await?;
    ensure!(status == StatusCode::OK, "{status} {chats}");
    let matches = chats
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter(|item| item.get("id") == Some(&json!(first_id)))
                .count()
        })
        .unwrap_or(0);
    ensure!(matches == 1, "duplicate idempotent chat in {chats}");
    Ok(())
}

#[tokio::test]
async fn cloud_targets_turns_and_history() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let mut boot = boot_cloud(true, false).await?;
    let host = &boot.host;
    let token = boot.token.clone();
    let project = create_project(
        host,
        &token,
        json!({"title":"mock project","instructions":"be exact","default_harness":"beta","default_model":"beta-deep"}),
    )
    .await?;
    let chat = create_chat(
        host,
        &token,
        json!({"title":"mock chat","project_id":id_text(&project)?}),
    )
    .await?;
    let chat = id_text(&chat)?;
    let targets_path = format!("/api/cloud/chats/{chat}/targets");
    let (status, targets) = host
        .api_json(Method::GET, &targets_path, &token, None)
        .await?;
    ensure!(status == StatusCode::OK, "{status} {targets}");
    let target_items = targets
        .get("targets")
        .and_then(Value::as_array)
        .context("targets list missing")?;
    let mut harnesses = Vec::new();
    for item in target_items {
        harnesses.push(
            item.get("harness")
                .and_then(Value::as_str)
                .context("target harness missing")?,
        );
    }
    harnesses.sort_unstable();
    ensure!(harnesses == ["alpha", "beta"], "{targets}");
    ensure!(
        targets.get("harness") == Some(&json!("beta"))
            && targets.get("model") == Some(&json!("beta-deep"))
            && targets.get("source") == Some(&json!("project")),
        "{targets}"
    );
    let foreign = native_login(host, &mut boot.fixture.smtp, SECOND_EMAIL).await?;
    let (status, response) = host
        .api_json(Method::GET, &targets_path, &foreign, None)
        .await?;
    ensure!(status == StatusCode::NOT_FOUND, "{status} {response}");
    let launches = boot.runtime_dir.join("launches.txt");
    let before = read_text_or_empty(&launches);
    let (status, response) = host
        .api_json(
            Method::POST,
            &format!("/api/cloud/chats/{chat}/switch"),
            &foreign,
            Some(&json!({"harness":"alpha","model":"alpha-fast"})),
        )
        .await?;
    ensure!(status == StatusCode::NOT_FOUND, "{status} {response}");
    ensure!(
        read_text_or_empty(&launches) == before,
        "foreign switch probed the runtime"
    );
    let first = submit_turn(host, &chat, &token, "first question", 0).await?;
    ensure!(
        answer_text(&first)?.starts_with("answer:sha256:02020:beta-deep:first question:h0"),
        "{}",
        answer_text(&first)?
    );
    let (status, stale) = post_turn(host, &chat, &token, "stale", 0, None, TURN_TIMEOUT).await?;
    ensure!(
        status == StatusCode::CONFLICT && stale == json!("cloud chat cursor changed"),
        "{status} {stale}"
    );
    let (status, response) = host
        .api_json(
            Method::POST,
            &format!("/api/cloud/chats/{chat}/switch"),
            &token,
            Some(&json!({"harness":"beta","model":"missing"})),
        )
        .await?;
    ensure!(status == StatusCode::CONFLICT, "{status} {response}");
    let (status, targets_after) = host
        .api_json(Method::GET, &targets_path, &token, None)
        .await?;
    ensure!(
        status == StatusCode::OK
            && targets_after.get("harness") == Some(&json!("beta"))
            && targets_after.get("model") == Some(&json!("beta-deep"))
            && targets_after.get("source") == Some(&json!("project")),
        "{status} {targets_after}"
    );
    let (status, response) = host
        .api_json(
            Method::POST,
            &format!("/api/cloud/chats/{chat}/switch"),
            &token,
            Some(&json!({"harness":"alpha","model":"alpha-fast"})),
        )
        .await?;
    ensure!(status == StatusCode::OK, "{status} {response}");
    let (status, targets_after) = host
        .api_json(Method::GET, &targets_path, &token, None)
        .await?;
    ensure!(
        status == StatusCode::OK
            && targets_after.get("harness") == Some(&json!("alpha"))
            && targets_after.get("model") == Some(&json!("alpha-fast"))
            && targets_after.get("source") == Some(&json!("chat")),
        "{status} {targets_after}"
    );
    let effort_items = targets_after
        .get("effort_options")
        .and_then(Value::as_array)
        .context("effort options missing")?;
    let mut values = Vec::new();
    for item in effort_items {
        values.push(
            item.get("value")
                .and_then(Value::as_str)
                .context("effort value missing")?,
        );
    }
    ensure!(values == ["low", "medium", "high"], "{targets_after}");
    let (status, effort) = host
        .api_json(
            Method::POST,
            &format!("/api/cloud/chats/{chat}/effort"),
            &token,
            Some(&json!({"thought_level":"high"})),
        )
        .await?;
    ensure!(
        status == StatusCode::OK && effort.get("thought_level") == Some(&json!("high")),
        "{status} {effort}"
    );
    let (status, response) = host
        .api_json(
            Method::POST,
            &format!("/api/cloud/chats/{chat}/effort"),
            &foreign,
            Some(&json!({"thought_level":"high"})),
        )
        .await?;
    ensure!(status == StatusCode::NOT_FOUND, "{status} {response}");
    let (status, targets_effort) = host
        .api_json(Method::GET, &targets_path, &token, None)
        .await?;
    ensure!(
        status == StatusCode::OK && targets_effort.get("effort") == Some(&json!("high")),
        "{status} {targets_effort}"
    );
    let head = current_head(host, &chat, &token).await?;
    let turn = submit_turn(host, &chat, &token, "tool heavy", head).await?;
    let events = turn.as_array().context("turn is not an array")?;
    let tool_updates: Vec<&Value> = events
        .iter()
        .filter_map(|event| event.get("update"))
        .filter(|update| update.get("sessionUpdate") == Some(&json!("tool_call")))
        .collect();
    ensure!(tool_updates.len() == 20, "{tool_updates:?}");
    let ids: BTreeSet<&str> = tool_updates
        .iter()
        .filter_map(|update| update.get("toolCallId").and_then(Value::as_str))
        .collect();
    ensure!(ids.len() == 20, "{tool_updates:?}");
    ensure!(
        tool_updates
            .iter()
            .all(|update| update.get("status") == Some(&json!("completed"))),
        "{tool_updates:?}"
    );
    ensure!(events.len() == 23, "{turn}");
    ensure!(
        answer_text(&turn)?.starts_with("answer:sha256:01010:alpha-fast:tool heavy:h2"),
        "{}",
        answer_text(&turn)?
    );
    let entries = read_jsonl(&boot.runtime_dir.join("prompts.jsonl"))?;
    let writes: Vec<&Value> = entries
        .iter()
        .filter(|entry| {
            entry.get("config_write").and_then(|write| write.get("id"))
                == Some(&json!("thought_level"))
        })
        .collect();
    ensure!(
        writes.iter().any(|entry| {
            entry
                .get("config_write")
                .and_then(|write| write.get("value"))
                == Some(&json!("high"))
        }),
        "{entries:?}"
    );
    let (status, history) = host
        .api_json(
            Method::GET,
            &format!("/api/cloud/chats/{chat}/history"),
            &token,
            None,
        )
        .await?;
    ensure!(status == StatusCode::OK, "{status} {history}");
    let expected_head = head + turn_len(&turn);
    ensure!(
        history.get("version") == Some(&json!(1))
            && history.get("logical_session_id") == Some(&json!(chat))
            && history.get("head") == Some(&json!(expected_head))
            && history.get("before").is_some_and(Value::is_null),
        "{history}"
    );
    let floor = history
        .get("floor")
        .and_then(Value::as_i64)
        .context("history floor missing")?;
    ensure!(floor <= expected_head, "{history}");
    let history_events = history
        .get("events")
        .and_then(Value::as_array)
        .context("history events missing")?;
    let mut seqs = Vec::new();
    for item in history_events {
        seqs.push(
            item.get("seq")
                .and_then(Value::as_i64)
                .context("history event seq missing")?,
        );
    }
    ensure!(
        seqs == (floor..=expected_head).collect::<Vec<_>>(),
        "history seqs {seqs:?}, floor {floor}, head {expected_head}"
    );
    let (status, older) = host
        .api_json(
            Method::GET,
            &format!("/api/cloud/chats/{chat}/history?before={floor}"),
            &token,
            None,
        )
        .await?;
    ensure!(
        status == StatusCode::OK
            && older.get("before") == Some(&json!(floor))
            && older.get("head") == Some(&json!(floor - 1)),
        "{status} {older}"
    );
    Ok(())
}

#[tokio::test]
async fn cloud_fragmented_preview_streams_only_visible_progress() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let boot = boot_cloud(true, false).await?;
    let host = &boot.host;
    let token = &boot.token;
    let chat = create_chat(host, token, json!({"title":"fragmented chat"})).await?;
    let chat = id_text(&chat)?;
    let request_id = Uuid::new_v4();
    let handle = spawn_post_turn(
        host,
        &chat,
        token,
        "fragmented answer",
        0,
        Some(request_id),
        Duration::from_secs(20),
    );
    wait_attempt_visible(host, &chat, token, request_id, &["generating"]).await?;
    let mut view = host
        .open_sse(&format!("/api/cloud/chats/{chat}/preview"), token)
        .await?;
    let mut texts = Vec::<String>::new();
    let deadline = Instant::now() + SSE_WINDOW;
    while Instant::now() < deadline {
        let data = expect_sse_data(&mut view, "preview", SSE_WINDOW).await?;
        if data.get("status") == Some(&json!("generating"))
            && let Some(text) = data.get("text").and_then(Value::as_str)
            && !text.is_empty()
        {
            texts.push(text.to_owned());
        }
        if texts.iter().any(|text| text.ends_with("part-three")) {
            break;
        }
    }
    drop(view);
    ensure!(
        texts.last().map(String::as_str) == Some("part-one part-two part-three"),
        "{texts:?}"
    );
    ensure!(
        texts.iter().all(|text| text.starts_with("part-one")),
        "{texts:?}"
    );
    ensure!(
        texts
            .iter()
            .all(|text| !text.contains("hidden thought") && !text.contains("hidden tool")),
        "{texts:?}"
    );
    let (status, fragmented) = finish_post(handle).await?;
    ensure!(status == StatusCode::OK, "{status} {fragmented}");
    ensure!(
        answer_text(&fragmented)? == "part-one part-two part-three",
        "{fragmented}"
    );
    Ok(())
}

#[tokio::test]
async fn cloud_keyed_attempt_preview_retry_and_conflict() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let boot = boot_cloud(true, false).await?;
    let host = &boot.host;
    let token = &boot.token;
    let chat = create_chat(host, token, json!({"title":"keyed chat"})).await?;
    let chat = id_text(&chat)?;
    let slow_after = current_head(host, &chat, token).await?;
    let request_id = Uuid::new_v4();
    let handle = spawn_post_turn(
        host,
        &chat,
        token,
        "slow answer",
        slow_after,
        Some(request_id),
        Duration::from_secs(20),
    );
    wait_attempt_visible(host, &chat, token, request_id, &["starting", "generating"]).await?;
    let mut first_view = host
        .open_sse(&format!("/api/cloud/chats/{chat}/preview"), token)
        .await?;
    let mut second_view = host
        .open_sse(&format!("/api/cloud/chats/{chat}/preview"), token)
        .await?;
    let mut seen = Vec::<String>::new();
    let deadline = Instant::now() + SSE_WINDOW;
    while Instant::now() < deadline && !seen.iter().any(|status| status == "saved") {
        let data = expect_sse_data(&mut first_view, "preview", SSE_WINDOW).await?;
        if let Some(status) = data.get("status").and_then(Value::as_str) {
            seen.push(status.to_owned());
        }
    }
    ensure!(
        seen.iter()
            .any(|status| matches!(status.as_str(), "generating" | "saving" | "saved")),
        "{seen:?}"
    );
    let data = expect_sse_data(&mut second_view, "preview", SSE_WINDOW).await?;
    ensure!(data.get("request_id") == Some(&json!(request_id)), "{data}");
    drop(first_view);
    drop(second_view);
    let (status, committed) = finish_post(handle).await?;
    ensure!(status == StatusCode::OK, "{status} {committed}");
    let final_attempt = wait_attempt_finished(host, &chat, token, request_id).await?;
    ensure!(
        final_attempt.get("status") == Some(&json!("saved"))
            && final_attempt
                .get("turn_id")
                .and_then(Value::as_str)
                .is_some_and(|turn| !turn.is_empty()),
        "{final_attempt}"
    );
    let expected_head = committed
        .as_array()
        .and_then(|events| events.last())
        .and_then(|event| event.get("seq"))
        .and_then(Value::as_i64)
        .context("committed turn head missing")?;
    ensure!(
        final_attempt.get("head") == Some(&json!(expected_head)),
        "{final_attempt} head {expected_head}"
    );
    let (status, retried) = post_turn(
        host,
        &chat,
        token,
        "slow answer",
        slow_after,
        Some(request_id),
        TURN_TIMEOUT,
    )
    .await?;
    ensure!(
        status == StatusCode::OK && retried == committed,
        "retry mismatch: {status} {retried} != {committed}"
    );
    let (status, retried_attempt) = attempt(host, &chat, token, request_id).await?;
    ensure!(
        status == StatusCode::OK
            && retried_attempt.get("turn_id") == final_attempt.get("turn_id")
            && retried_attempt.get("head") == Some(&json!(expected_head)),
        "{status} {retried_attempt} != {final_attempt}"
    );
    let (status, mismatch) = post_turn(
        host,
        &chat,
        token,
        "different",
        slow_after,
        Some(request_id),
        TURN_TIMEOUT,
    )
    .await?;
    ensure!(status == StatusCode::CONFLICT, "{status} {mismatch}");
    Ok(())
}

#[tokio::test]
async fn cloud_unkeyed_attempt_preview_exposes_turn() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let boot = boot_cloud(true, false).await?;
    let host = &boot.host;
    let token = &boot.token;
    let chat = create_chat(host, token, json!({"title":"immediate chat"})).await?;
    let chat = id_text(&chat)?;
    let immediate_head = current_head(host, &chat, token).await?;
    let handle = spawn_post_turn(
        host,
        &chat,
        token,
        "slow answer",
        immediate_head,
        None,
        Duration::from_secs(20),
    );
    let mut view = host
        .open_sse(&format!("/api/cloud/chats/{chat}/preview"), token)
        .await?;
    let mut immediate_seen = None;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let data = expect_sse_data(&mut view, "preview", SSE_WINDOW).await?;
        let active = data
            .get("status")
            .and_then(Value::as_str)
            .is_some_and(|status| {
                matches!(status, "starting" | "compacting" | "generating" | "saving")
            });
        if data.get("request_id").is_none_or(Value::is_null) && active {
            immediate_seen = Some(data);
            break;
        }
    }
    drop(view);
    let seen = immediate_seen.context("immediate unkeyed attempt was not visible")?;
    ensure!(
        seen.get("turn_id")
            .and_then(Value::as_str)
            .is_some_and(|turn| !turn.is_empty()),
        "{seen}"
    );
    let (status, immediate) = finish_post(handle).await?;
    ensure!(status == StatusCode::OK, "{status} {immediate}");
    ensure!(
        immediate
            .as_array()
            .and_then(|events| events.first())
            .and_then(|event| event.get("seq"))
            == Some(&json!(immediate_head + 1)),
        "{immediate}"
    );
    Ok(())
}

#[tokio::test]
async fn cloud_disconnected_keyed_attempt_commits_atomically() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let boot = boot_cloud(true, false).await?;
    let host = &boot.host;
    let token = &boot.token;
    let chat = create_chat(host, token, json!({"title":"disconnect chat"})).await?;
    let chat = id_text(&chat)?;
    let disconnect_head = current_head(host, &chat, token).await?;
    let disconnect_id = Uuid::new_v4();
    let mut view = host
        .open_sse(&format!("/api/cloud/chats/{chat}/preview"), token)
        .await?;
    let disconnected = send_raw_prompt(
        host,
        &chat,
        token,
        "slow save",
        disconnect_head,
        disconnect_id,
    )
    .await?;
    let mut terminal = None;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let data = expect_sse_data(&mut view, "preview", SSE_WINDOW).await?;
        if data.get("request_id") == Some(&json!(disconnect_id))
            && data
                .get("status")
                .and_then(Value::as_str)
                .is_some_and(|status| matches!(status, "saving" | "saved"))
        {
            terminal = data
                .get("status")
                .and_then(Value::as_str)
                .map(str::to_owned);
            break;
        }
    }
    ensure!(
        matches!(terminal.as_deref(), Some("saving" | "saved")),
        "attempt did not reach saving"
    );
    drop(view);
    drop(disconnected);
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut committed = false;
    while Instant::now() < deadline {
        let count = events(host, &chat, token, disconnect_head).await?.len();
        ensure!(
            count == 0 || count == 63,
            "partial turn became visible: {count}"
        );
        if count == 63 {
            committed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    ensure!(committed, "disconnected caller prevented committed turn");
    let disconnected_attempt = wait_attempt_finished(host, &chat, token, disconnect_id).await?;
    ensure!(
        disconnected_attempt.get("status") == Some(&json!("saved")),
        "{disconnected_attempt}"
    );
    Ok(())
}

#[tokio::test]
async fn cloud_failed_attempt_is_not_committed() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let boot = boot_cloud(true, false).await?;
    let host = &boot.host;
    let token = &boot.token;
    let chat = create_chat(host, token, json!({"title":"failure chat"})).await?;
    let chat = id_text(&chat)?;
    let fail_head = current_head(host, &chat, token).await?;
    let failed_id = Uuid::new_v4();
    let (status, failure) = post_turn(
        host,
        &chat,
        token,
        "fail now",
        fail_head,
        Some(failed_id),
        TURN_TIMEOUT,
    )
    .await?;
    ensure!(status == StatusCode::BAD_GATEWAY, "{status} {failure}");
    ensure!(
        current_head(host, &chat, token).await? == fail_head,
        "failed turn partially committed"
    );
    let (status, attempt) = attempt(host, &chat, token, failed_id).await?;
    ensure!(
        status == StatusCode::OK && attempt.get("status") == Some(&json!("failed")),
        "{status} {attempt}"
    );
    Ok(())
}

#[tokio::test]
async fn cloud_work_form_live_notifications_are_owner_scoped() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let mut boot = boot_cloud(true, false).await?;
    let host = &boot.host;
    let token = boot.token.clone();
    let foreign = native_login(host, &mut boot.fixture.smtp, SECOND_EMAIL).await?;
    let mut owner_live = host.open_sse("/api/live/changes", &token).await?;
    let mut foreign_live = host.open_sse("/api/live/changes", &foreign).await?;
    for reader in [&mut owner_live, &mut foreign_live] {
        let data = expect_sse_data(reader, "live_changed", SSE_WINDOW).await?;
        ensure!(data == json!({}), "{data}");
    }
    let (status, created) = host
        .api_json(
            Method::POST,
            "/api/works",
            &token,
            Some(&json!({"title":"forms work"})),
        )
        .await?;
    ensure!(status == StatusCode::CREATED, "{status} {created}");
    let work = id_text(&created)?;
    let data = expect_sse_data(&mut owner_live, "live_changed", SSE_WINDOW).await?;
    ensure!(data == json!({}), "{data}");
    foreign_live
        .expect_idle(Duration::from_millis(150))
        .await
        .context("foreign owner received work live notification")?;
    let (status, accepted) = host
        .api_json(
            Method::POST,
            &format!("/api/works/{work}/prompts"),
            &token,
            Some(&json!({"text":"form please"})),
        )
        .await?;
    ensure!(status == StatusCode::ACCEPTED, "{status} {accepted}");
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut form_id = None;
    let mut last_attention = Value::Null;
    while Instant::now() < deadline {
        let (status, attention) = host
            .api_json(Method::GET, "/api/attention", &token, None)
            .await?;
        ensure!(status == StatusCode::OK, "{status} {attention}");
        last_attention = attention.clone();
        if let Some(forms) = attention.as_array().map(|items| {
            items
                .iter()
                .filter(|item| {
                    item.get("kind") == Some(&json!("work"))
                        && item.get("id") == Some(&json!(work))
                        && item.get("type") == Some(&json!("form"))
                })
                .collect::<Vec<_>>()
        }) && let Some(form) = forms.first()
        {
            form_id = form
                .get("decision_id")
                .and_then(Value::as_str)
                .filter(|decision| !decision.is_empty())
                .map(str::to_owned);
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let form_id = form_id.context(format!("form attention missing: {last_attention}"))?;
    let data = expect_sse_data(&mut owner_live, "live_changed", SSE_WINDOW).await?;
    ensure!(data == json!({}), "{data}");
    let form_path = format!("/api/works/{work}/forms/{form_id}");
    let (status, form) = host.api_json(Method::GET, &form_path, &token, None).await?;
    ensure!(
        status == StatusCode::OK && json_truthy(form.get("fields")),
        "{status} {form}"
    );
    let (status, response) = host
        .api_json(Method::GET, &form_path, &foreign, None)
        .await?;
    ensure!(status == StatusCode::NOT_FOUND, "{status} {response}");
    let (status, resolved) = host
        .api_json(
            Method::POST,
            &form_path,
            &token,
            Some(&json!({"action":"accept","content":{"choice":"one"}})),
        )
        .await?;
    ensure!(
        status == StatusCode::OK && resolved.get("status") == Some(&json!("resolved")),
        "{status} {resolved}"
    );
    let data = expect_sse_data(&mut owner_live, "live_changed", SSE_WINDOW).await?;
    ensure!(data == json!({}), "{data}");
    let (status, closed) = host
        .api_json(Method::DELETE, &format!("/api/works/{work}"), &token, None)
        .await?;
    ensure!(status == StatusCode::NO_CONTENT, "{status} {closed}");
    let data = expect_sse_data(&mut owner_live, "live_changed", SSE_WINDOW).await?;
    ensure!(data == json!({}), "{data}");
    Ok(())
}

#[tokio::test]
async fn cloud_secret_chat_controls_are_live_and_owner_scoped() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let mut boot = boot_cloud(true, false).await?;
    let host = &boot.host;
    let token = boot.token.clone();
    let foreign = native_login(host, &mut boot.fixture.smtp, SECOND_EMAIL).await?;
    let (status, secret) = host
        .api_json(Method::POST, "/api/secret-chats", &token, None)
        .await?;
    ensure!(
        status == StatusCode::CREATED
            && secret
                .get("expires_at_ms")
                .and_then(Value::as_i64)
                .is_some(),
        "{status} {secret}"
    );
    let secret_id = id_text(&secret)?;
    let base = format!("/api/secret-chats/{secret_id}");
    let (status, secret_status) = host
        .api_json(Method::GET, &format!("{base}/status"), &token, None)
        .await?;
    ensure!(
        status == StatusCode::OK
            && secret_status.get("expires_at_ms") == secret.get("expires_at_ms"),
        "{status} {secret_status}"
    );
    let (status, controls) = host
        .api_json(Method::GET, &format!("{base}/controls"), &token, None)
        .await?;
    ensure!(status == StatusCode::OK, "{status} {controls}");
    let model_items = controls
        .get("models")
        .and_then(Value::as_array)
        .context("secret models missing")?;
    let mut models = Vec::new();
    for item in model_items {
        models.push(
            item.get("id")
                .and_then(Value::as_str)
                .context("secret model id missing")?,
        );
    }
    ensure!(models == ["alpha-fast", "beta-deep", "tiny"], "{controls}");
    ensure!(
        controls.get("current_model") == Some(&json!("alpha-fast")),
        "{controls}"
    );
    let thought = controls
        .get("config_options")
        .and_then(Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("category") == Some(&json!("thought_level")))
        })
        .context("thought-level control missing")?;
    ensure!(
        thought
            .get("kind")
            .and_then(|kind| kind.get("current_value"))
            == Some(&json!("medium")),
        "{controls}"
    );
    let (status, response) = host
        .api_json(Method::GET, &format!("{base}/controls"), &foreign, None)
        .await?;
    ensure!(status == StatusCode::NOT_FOUND, "{status} {response}");
    let (status, searched) = host
        .api_json(Method::GET, &format!("{base}/models?q=beta"), &token, None)
        .await?;
    let match_items = searched
        .get("matches")
        .and_then(Value::as_array)
        .context("secret model matches missing")?;
    let mut matches = Vec::new();
    for item in match_items {
        matches.push(
            item.get("id")
                .and_then(Value::as_str)
                .context("secret model match id missing")?,
        );
    }
    ensure!(
        status == StatusCode::OK && matches == ["beta-deep"],
        "{status} {searched}"
    );
    for (suffix, body, key) in [
        ("model", json!({"model_id":"beta-deep"}), "model_id"),
        ("effort", json!({"thought_level":"high"}), "thought_level"),
        ("mode", json!({"mode_id":"manual"}), "mode_id"),
    ] {
        let (status, result) = host
            .api_json(
                Method::POST,
                &format!("{base}/{suffix}"),
                &token,
                Some(&body),
            )
            .await?;
        let expected = body.get(key).cloned().unwrap_or(Value::Null);
        ensure!(
            status == StatusCode::OK && result.get(key) == Some(&expected),
            "{suffix}: {status} {result}"
        );
    }
    let (status, response) = host
        .api_json(
            Method::POST,
            &format!("{base}/model"),
            &foreign,
            Some(&json!({"model_id":"beta-deep"})),
        )
        .await?;
    ensure!(status == StatusCode::NOT_FOUND, "{status} {response}");
    Ok(())
}

#[tokio::test]
async fn cloud_capacity_requires_target_model_budgets() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let boot = boot_cloud(false, false).await?;
    let host = &boot.host;
    let token = &boot.token;
    let project = create_project(host, token, json!({"title":"plain project"})).await?;
    let chat = create_chat(
        host,
        token,
        json!({"title":"plain chat","project_id":id_text(&project)?}),
    )
    .await?;
    let chat = id_text(&chat)?;
    let (status, body) = post_turn(host, &chat, token, "hello", 0, None, TURN_TIMEOUT).await?;
    ensure!(
        status == StatusCode::PAYLOAD_TOO_LARGE
            && body == json!("hosted chat capacity is not configured"),
        "{status} {body}"
    );
    Ok(())
}

#[tokio::test]
async fn cloud_compaction_reuses_summaries_and_enforces_capacity() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let boot = boot_cloud(true, true).await?;
    let host = &boot.host;
    let token = &boot.token;
    let project = create_project(host, token, json!({"title":"compact project"})).await?;
    let chat = create_chat(
        host,
        token,
        json!({"title":"compact chat","project_id":id_text(&project)?}),
    )
    .await?;
    let chat = id_text(&chat)?;
    let (status, response) = host
        .api_json(
            Method::POST,
            &format!("/api/cloud/chats/{chat}/switch"),
            token,
            Some(&json!({"harness":"alpha","model":"tiny"})),
        )
        .await?;
    ensure!(status == StatusCode::OK, "{status} {response}");
    let mut head = 0;
    for index in 0..16 {
        let text = format!("compact turn {index} {}", "word ".repeat(60));
        let (status, turn) = post_turn(host, &chat, token, &text, head, None, TURN_TIMEOUT).await?;
        if status == StatusCode::PAYLOAD_TOO_LARGE {
            break;
        }
        ensure!(status == StatusCode::OK, "{status} {turn}");
        head += turn_len(&turn);
    }
    ensure!(head > 0, "no compaction turn committed");
    let entries = read_jsonl(&boot.runtime_dir.join("prompts.jsonl"))?;
    let conversation_entries: Vec<&Value> = entries
        .iter()
        .filter(|entry| entry.get("conversation_summary").is_some())
        .collect();
    ensure!(
        !conversation_entries.is_empty(),
        "mock did not capture hosted prompts"
    );
    ensure!(
        conversation_entries.iter().any(|entry| {
            entry
                .get("conversation_summary")
                .and_then(Value::as_str)
                .is_some_and(|summary| !summary.is_empty())
        }),
        "compaction summary was not used"
    );
    let summarized = entries
        .iter()
        .filter(|entry| entry.get("message") == Some(&json!("summary")))
        .count();
    let (status, reuse_turn) = post_turn(
        host,
        &chat,
        token,
        "reuse compacted context",
        head,
        None,
        TURN_TIMEOUT,
    )
    .await?;
    ensure!(status == StatusCode::OK, "{status} {reuse_turn}");
    head += turn_len(&reuse_turn);
    let entries = read_jsonl(&boot.runtime_dir.join("prompts.jsonl"))?;
    let later_summaries: Vec<&Value> = entries
        .iter()
        .filter(|entry| entry.get("message") == Some(&json!("summary")))
        .collect();
    ensure!(
        later_summaries.len() == summarized
            || later_summaries.iter().skip(summarized).any(|entry| {
                entry
                    .get("prior_summary")
                    .and_then(Value::as_str)
                    .is_some_and(|summary| !summary.is_empty())
            }),
        "compaction did not reuse the stored summary: {entries:?}"
    );
    ensure!(
        entries
            .last()
            .and_then(|entry| entry.get("conversation_summary"))
            .and_then(Value::as_str)
            .is_some_and(|summary| !summary.is_empty()),
        "reuse prompt omitted compaction summary: {entries:?}"
    );
    let oversized_text = format!("oversized input {}", "x".repeat(20_000));
    let (status, oversized) = post_turn(
        host,
        &chat,
        token,
        &oversized_text,
        head,
        None,
        LONG_TURN_TIMEOUT,
    )
    .await?;
    ensure!(
        status == StatusCode::PAYLOAD_TOO_LARGE,
        "{status} {oversized}"
    );
    ensure!(
        current_head(host, &chat, token).await? == head,
        "oversized input committed"
    );

    let no_progress = create_chat(host, token, json!({"title":"no progress chat"})).await?;
    let no_progress = id_text(&no_progress)?;
    let (status, response) = host
        .api_json(
            Method::POST,
            &format!("/api/cloud/chats/{no_progress}/switch"),
            token,
            Some(&json!({"harness":"alpha","model":"alpha-fast"})),
        )
        .await?;
    ensure!(status == StatusCode::OK, "{status} {response}");
    let large_history = format!("large prior turn {}", "word ".repeat(3000));
    let (status, large_turn) = post_turn(
        host,
        &no_progress,
        token,
        &large_history,
        0,
        None,
        LONG_TURN_TIMEOUT,
    )
    .await?;
    ensure!(status == StatusCode::OK, "{status} {large_turn}");
    let large_head = events(host, &no_progress, token, 0).await?.len() as i64;
    let (status, response) = host
        .api_json(
            Method::POST,
            &format!("/api/cloud/chats/{no_progress}/switch"),
            token,
            Some(&json!({"harness":"alpha","model":"tiny"})),
        )
        .await?;
    ensure!(status == StatusCode::OK, "{status} {response}");
    let (status, compact_failure) = post_turn(
        host,
        &no_progress,
        token,
        "small follow-up",
        large_head,
        None,
        LONG_TURN_TIMEOUT,
    )
    .await?;
    ensure!(
        status == StatusCode::PAYLOAD_TOO_LARGE,
        "{status} {compact_failure}"
    );
    ensure!(
        events(host, &no_progress, token, 0).await?.len() as i64 == large_head,
        "failed compaction partially committed"
    );
    Ok(())
}

#[tokio::test]
async fn cloud_index_repair_survives_deleted_and_damaged_rows() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let boot = boot_cloud(true, false).await?;
    let CloudBoot {
        directory,
        runtime,
        mut fixture,
        host,
        token,
        ..
    } = boot;
    let chat = create_chat(&host, &token, json!({"title":"repair chat"})).await?;
    let chat = id_text(&chat)?;
    let (status, turn) =
        post_turn(&host, &chat, &token, "repair index", 0, None, TURN_TIMEOUT).await?;
    ensure!(status == StatusCode::OK, "{status} {turn}");
    host.stop().await?;
    let database_path = directory.path().join("cloud.sqlite3");
    {
        let connection = connect_cloud_database(&database_path).await?;
        connection
            .execute(
                "DELETE FROM chat_turn_index WHERE chat_id = ?",
                [chat.as_str()],
            )
            .await?;
        connection
            .execute(
                "DELETE FROM chat_turn_bindings WHERE chat_id = ?",
                [chat.as_str()],
            )
            .await?;
    }
    let host = fixture.start(&runtime).await?;
    let token = native_login(&host, &mut fixture.smtp, EMAIL).await?;
    let (status, repaired) = host
        .api_json(
            Method::GET,
            &format!("/api/cloud/chats/{chat}/history"),
            &token,
            None,
        )
        .await?;
    ensure!(
        status == StatusCode::OK
            && repaired
                .get("events")
                .and_then(Value::as_array)
                .is_some_and(|events| !events.is_empty()),
        "{status} {repaired}"
    );
    host.stop().await?;
    {
        let connection = connect_cloud_database(&database_path).await?;
        let mut rows = connection
            .query(
                "SELECT COUNT(*) FROM chat_turn_index WHERE chat_id = ? AND harness IS NULL AND model IS NULL AND native_session_id IS NULL",
                [chat.as_str()],
            )
            .await?;
        let row = rows.next().await?.context("missing index count row")?;
        let count: i64 = row.get(0)?;
        ensure!(count == 1, "repaired index count was {count}");
        connection
            .execute(
                "UPDATE chat_turn_index SET answer_seq = start_seq WHERE chat_id = ?",
                [chat.as_str()],
            )
            .await?;
    }
    let host = fixture.start(&runtime).await?;
    let token = native_login(&host, &mut fixture.smtp, EMAIL).await?;
    let (status, repaired) = host
        .api_json(
            Method::GET,
            &format!("/api/cloud/chats/{chat}/history"),
            &token,
            None,
        )
        .await?;
    ensure!(
        status == StatusCode::OK
            && repaired
                .get("events")
                .and_then(Value::as_array)
                .is_some_and(|events| !events.is_empty()),
        "{status} {repaired}"
    );
    Ok(())
}

#[tokio::test]
async fn cloud_crash_attempt_becomes_unknown_after_restart() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let boot = boot_cloud(true, false).await?;
    let CloudBoot {
        runtime,
        mut fixture,
        host,
        token,
        ..
    } = boot;
    let chat = create_chat(&host, &token, json!({"title":"crash chat"})).await?;
    let chat = id_text(&chat)?;
    let request_id = Uuid::new_v4();
    let pending = send_raw_prompt(&host, &chat, &token, "slow answer", 0, request_id).await?;
    wait_attempt_visible(
        &host,
        &chat,
        &token,
        request_id,
        &["starting", "generating"],
    )
    .await?;
    drop(pending);
    host.stop().await?;
    let host = fixture.start(&runtime).await?;
    let token = native_login(&host, &mut fixture.smtp, EMAIL).await?;
    let (status, attempt) = attempt(&host, &chat, &token, request_id).await?;
    ensure!(
        status == StatusCode::OK && attempt.get("status") == Some(&json!("unknown")),
        "{status} {attempt}"
    );
    let (status, retry) = post_turn(
        &host,
        &chat,
        &token,
        "slow answer",
        0,
        Some(request_id),
        TURN_TIMEOUT,
    )
    .await?;
    ensure!(status == StatusCode::CONFLICT, "{status} {retry}");
    ensure!(
        events(&host, &chat, &token, 0).await?.is_empty(),
        "crashed attempt committed events"
    );
    Ok(())
}
