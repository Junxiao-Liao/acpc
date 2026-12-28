use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::interactive::InteractiveRun;
use acpc_e2e::pty::PtySession;
use acpc_e2e::resolve_acpc_bin;
use acpc_e2e::tui_support::{END_OF_INPUT, ENTER};
use anyhow::Context;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Value, json};
use tokio::net::TcpListener;

const CHAT: &str = "3f1f0f55-1d0c-4d0e-9d7e-5b8a7b1f0a01";

async fn prompt(
    Path(chat): Path<String>,
    State(is_asked): State<Arc<AtomicBool>>,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    if body["text"] == "too much" {
        return (StatusCode::TOO_MANY_REQUESTS, Json(json!({})));
    }
    is_asked.store(true, Ordering::Relaxed);
    let accepted = json!({"request_id":chat,"status":"starting","head":0});
    (StatusCode::ACCEPTED, Json(accepted))
}

async fn attempt(Path(chat): Path<String>) -> Json<Value> {
    Json(json!({"request_id":chat,"status":"failed","head":3,"error":"cut off"}))
}

async fn events(
    Path(chat): Path<String>,
    Query(query): Query<HashMap<String, i64>>,
    State(is_asked): State<Arc<AtomicBool>>,
) -> Json<Value> {
    if !is_asked.load(Ordering::Relaxed) || query["after_seq"] == 3 {
        return Json(json!([]));
    }
    let answer = format!("answer for {chat}");
    Json(json!([
        {"kind":"agent_update","seq":2,"update":{"content":{"text":answer}}},
        {"kind":"prompt_failed","seq":3,"reason":"cut off"},
    ]))
}

async fn start_cloud_host() -> anyhow::Result<String> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let origin = format!("http://{}", listener.local_addr()?);
    let routes = Router::new()
        .route("/api/cloud/chats/{id}/events", get(events))
        .route("/api/cloud/chats/{id}/attempt", get(attempt))
        .route("/api/cloud/chats/{id}/prompts", post(prompt))
        .with_state(Arc::default());
    tokio::spawn(async move { axum::serve(listener, routes).await });
    Ok(origin)
}

#[tokio::test]
async fn a_failed_command_keeps_the_open_chat() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let origin = start_cloud_host().await?;
    let arguments = [
        "--data-dir",
        world.data_dir.to_str().context("UTF-8 path")?,
        "--remote-host",
        &origin,
        "--remote-control-token",
        "cloud-token",
    ]
    .map(str::to_owned);
    let pty = PtySession::spawn(
        resolve_acpc_bin().to_str().context("UTF-8 binary")?,
        &arguments,
        &[],
        &world.workspace,
    )?;
    pty.wait_for_text("Connected to", 10).await?;
    for (line, shown) in [
        (format!("/open {CHAT}"), format!("Opened chat {CHAT}")),
        ("/open abc".to_owned(), "Error: invalid".to_owned()),
        (
            "too much".to_owned(),
            "Error: the server answered with an error (429".to_owned(),
        ),
        ("hello".to_owned(), format!("answer for {CHAT}")),
        ("too much".to_owned(), "Error: cut off".to_owned()),
    ] {
        pty.write_str(&line)?;
        pty.write(ENTER)?;
        pty.wait_for_text(&shown, 10).await?;
    }
    pty.write(END_OF_INPUT)?;
    let outcome = pty.wait_exit(10).await?;
    assert!(outcome.status.success(), "{:?}", outcome.status);
    Ok(())
}

#[tokio::test]
async fn piped_commands_stop_at_the_first_failure() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let origin = start_cloud_host().await?;
    let mut command = world.command();
    command.args([
        "--remote-host",
        &origin,
        "--remote-control-token",
        "cloud-token",
    ]);
    let mut run = InteractiveRun::spawn(command)?;
    for line in [format!("/open {CHAT}"), "/open abc".into(), "hello".into()] {
        run.write_line(&line).await?;
    }
    run.close_stdin();
    assert_eq!(run.wait_exit(10).await?, Some(1), "{}", run.stderr_text());
    assert!(
        !run.stdout_text().contains("answer for"),
        "{}",
        run.stdout_text()
    );
    Ok(())
}
