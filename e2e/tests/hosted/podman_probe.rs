use acpc_e2e::failure_details::ShownAsyncCommand;
use std::collections::BTreeSet;
use std::fs::OpenOptions;
use std::path::Path;
use std::time::Duration;

use acpc_e2e::hosted_support::cloud_runtime::{
    CloudFixture, CloudHost, TurnRequest, events, native_login, post_turn, spawn_post_turn,
};
use acpc_e2e::hosted_support::{NAME, SECOND_NAME};
use acpc_e2e::resolve_acpc_host_bin;
use anyhow::{Context, ensure};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tokio::process::Command;
use tokio::time::{Instant, timeout};

use super::podman_runtime::{
    RealRuntime, assert_container_set, find_podman, hosted_containers, podman,
    prepare_real_runtime, write_runtime,
};

const LONG_TURN: Duration = Duration::from_secs(60);

async fn probe_runtime_contract(real: &RealRuntime) -> anyhow::Result<()> {
    let output = timeout(
        Duration::from_secs(30),
        Command::new(resolve_acpc_host_bin())
            .arg("--check-agents-config")
            .arg(&real.runtime)
            .env("ACPC_HOST_TEST_SENTINEL", "host-only-test-value")
            .shown_output(),
    )
    .await??;
    ensure!(
        output.status.success() && output.stdout == b"Hosted runtime ready\n",
        "hosted runtime probe failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_container_set(&real.initial_containers).await?;
    let root = real.runtime.parent().context("runtime has no parent")?;
    let podman = find_podman()?;
    let image = serde_json::from_str::<Value>(&std::fs::read_to_string(&real.runtime)?)?["own_harnesses"]["fixture"]["image"]
        .as_str()
        .context("runtime image missing")?
        .to_owned();
    let false_config = root.join("false-runtime.json");
    write_runtime(
        &false_config,
        Path::new("/usr/bin/false"),
        &image,
        "/usr/bin/false",
        &[],
        &real.folder,
    )?;
    let output = timeout(
        Duration::from_secs(20),
        Command::new(resolve_acpc_host_bin())
            .arg("--check-agents-config")
            .arg(&false_config)
            .shown_output(),
    )
    .await??;
    ensure!(
        !output.status.success()
            && String::from_utf8_lossy(&output.stderr).contains("rootless Podman is unavailable"),
        "non-rootless probe mismatch: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let early_config = root.join("early-runtime.json");
    write_runtime(
        &early_config,
        &podman,
        &image,
        "/usr/bin/false",
        &[],
        &real.folder,
    )?;
    let output = timeout(
        Duration::from_secs(20),
        Command::new(resolve_acpc_host_bin())
            .arg("--check-agents-config")
            .arg(&early_config)
            .shown_output(),
    )
    .await??;
    ensure!(
        !output.status.success(),
        "early-exiting hosted runtime unexpectedly succeeded"
    );
    assert_container_set(&real.initial_containers).await
}

fn turn_events(body: &Value) -> anyhow::Result<&[Value]> {
    body.as_array()
        .map(Vec::as_slice)
        .context("cloud turn response was not an array")
}

fn assert_cloud_turn(
    body: &Value,
    chat: &str,
    first_seq: i64,
    text: &str,
    answer: &str,
) -> anyhow::Result<()> {
    let events = turn_events(body)?;
    ensure!(events.len() == 3, "cloud turn length mismatch: {events:?}");
    let kinds: Vec<_> = events
        .iter()
        .map(|event| event["kind"].as_str().unwrap_or(""))
        .collect();
    ensure!(
        kinds == ["prompt_submitted", "agent_update", "prompt_finished"],
        "cloud turn kinds mismatch: {events:?}"
    );
    for (offset, event) in events.iter().enumerate() {
        ensure!(event["seq"].as_i64() == Some(first_seq + offset as i64));
        ensure!(event["logical_session_id"].as_str() == Some(chat));
    }
    let turn_id = events[0]["turn_id"].as_str().context("turn id missing")?;
    ensure!(events[2]["turn_id"].as_str() == Some(turn_id));
    ensure!(events[0]["text"].as_str() == Some(text));
    ensure!(events[1]["update"]["messageId"].as_str() == Some(turn_id));
    ensure!(
        events[1]["update"]["content"]["text"].as_str() == Some(answer),
        "cloud answer mismatch: {events:?}"
    );
    Ok(())
}

async fn create_project_and_chat(
    host: &CloudHost,
    token: &str,
    title: &str,
) -> anyhow::Result<String> {
    let (status, project) = host
        .api_json(
            Method::POST,
            "/api/cloud/projects",
            token,
            Some(&json!({"title":title,"instructions":"Prefer plain text"})),
        )
        .await?;
    ensure!(
        status == StatusCode::CREATED,
        "project create: {status} {project}"
    );
    let (status, chat) = host
        .api_json(
            Method::POST,
            "/api/cloud/chats",
            token,
            Some(&json!({"title":title,"project_id":project["id"]})),
        )
        .await?;
    ensure!(
        status == StatusCode::CREATED,
        "chat create: {status} {chat}"
    );
    chat["id"]
        .as_str()
        .map(str::to_owned)
        .context("chat id missing")
}

async fn wait_for_held_turn(
    initial: &BTreeSet<String>,
    handle: &tokio::task::JoinHandle<anyhow::Result<(StatusCode, Value)>>,
) -> anyhow::Result<String> {
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        ensure!(!handle.is_finished(), "held turn returned before its gate");
        let started: Vec<_> = hosted_containers()
            .await?
            .difference(initial)
            .cloned()
            .collect();
        for container in started {
            let ready = podman(vec![
                "exec".into(),
                container.clone(),
                "sh".into(),
                "-c".into(),
                "test -f /tmp/acpc-turn-ready".into(),
            ])
            .await?;
            if ready.status.success() {
                return Ok(container);
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    anyhow::bail!("timed out waiting for held turn")
}

async fn probe_turn(
    host: &CloudHost,
    chat: &str,
    token: &str,
    text: &str,
    after_seq: i64,
) -> anyhow::Result<(StatusCode, Value)> {
    post_turn(
        host,
        TurnRequest {
            chat,
            token,
            text,
            after_seq,
            request_id: None,
            wait: LONG_TURN,
        },
    )
    .await
}

async fn cloud_admission_case(
    host: &CloudHost,
    token: &str,
    foreign: &str,
    initial: &BTreeSet<String>,
) -> anyhow::Result<()> {
    let held = create_project_and_chat(host, token, "held chat").await?;
    let other = create_project_and_chat(host, token, "independent chat").await?;
    let mut pending = spawn_post_turn(
        host,
        TurnRequest {
            chat: &held,
            token,
            text: "cloud held test",
            after_seq: 0,
            request_id: None,
            wait: LONG_TURN,
        },
    );
    let container = wait_for_held_turn(initial, &pending).await?;
    let release = async {
        let (status, busy) = probe_turn(host, &held, token, "cloud first test", 0).await?;
        ensure!(
            status == StatusCode::CONFLICT && busy == json!("cloud chat turn already running"),
            "busy admission mismatch: {status} {busy}"
        );
        let (status, _) = probe_turn(host, &held, foreign, "cloud first test", 0).await?;
        ensure!(
            status == StatusCode::NOT_FOUND,
            "foreign admission: {status}"
        );
        ensure!(events(host, &held, token, 0).await?.is_empty());
        let (status, independent) = probe_turn(host, &other, token, "cloud first test", 0).await?;
        ensure!(
            status == StatusCode::OK,
            "independent turn: {status} {independent}"
        );
        assert_cloud_turn(
            &independent,
            &other,
            1,
            "cloud first test",
            "cloud first answer",
        )?;
        anyhow::Ok(())
    };
    let admission = release.await;
    let released = podman(vec![
        "exec".into(),
        container,
        "sh".into(),
        "-c".into(),
        "touch /tmp/acpc-turn-release".into(),
    ])
    .await?;
    ensure!(
        released.status.success(),
        "held turn release failed: {} admission: {admission:?}",
        String::from_utf8_lossy(&released.stderr)
    );
    admission?;
    let (status, body) = timeout(Duration::from_secs(30), &mut pending)
        .await
        .context("held turn did not finish")???;
    ensure!(
        status == StatusCode::OK,
        "held turn failed: {status} {body}"
    );
    assert_cloud_turn(&body, &held, 1, "cloud held test", "cloud held answer")?;
    ensure!(events(host, &held, token, 0).await?.as_slice() == turn_events(&body)?);
    let (status, stale) = probe_turn(host, &held, token, "cloud first test", 0).await?;
    ensure!(
        status == StatusCode::CONFLICT && stale == json!("cloud chat cursor changed"),
        "stale admission mismatch: {status} {stale}"
    );
    let (status, retry) = probe_turn(host, &held, token, "cloud retry test", 3).await?;
    ensure!(status == StatusCode::OK, "retry failed: {status} {retry}");
    assert_cloud_turn(&retry, &held, 4, "cloud retry test", "cloud retry answer")?;
    let (status, failure) = probe_turn(host, &held, token, "cloud failing test", 6).await?;
    ensure!(
        status == StatusCode::BAD_GATEWAY && failure["head"] == 8,
        "failure status: {status} {failure}"
    );
    let kept = events(host, &held, token, 6).await?;
    ensure!(
        kept.len() == 2 && kept[1]["kind"] == "prompt_failed",
        "failed turn: {kept:?}"
    );
    Ok(())
}

async fn assert_symlinked_workspace_is_refused_until_removed(
    host: &CloudHost,
    workspace_root: &Path,
    token: &str,
) -> anyhow::Result<String> {
    let second_chat = create_project_and_chat(host, token, "second cloud chat").await?;
    let sibling = workspace_root.join("sibling-fixture");
    std::fs::create_dir(&sibling)?;
    std::fs::write(sibling.join("durable-marker"), "chat-only")?;
    let symlink = workspace_root.join(&second_chat);
    std::os::unix::fs::symlink(&sibling, &symlink)?;
    let (status, rejected) = probe_turn(host, &second_chat, token, "cloud first test", 0).await?;
    ensure!(
        status == StatusCode::BAD_GATEWAY
            && rejected["error"] == "hosted chat workspace unavailable",
        "symlinked workspace status: {status} {rejected}"
    );
    ensure!(events(host, &second_chat, token, 0).await?.is_empty());
    std::fs::remove_file(&symlink)?;
    let (status, second) = probe_turn(host, &second_chat, token, "cloud first test", 0).await?;
    ensure!(
        status == StatusCode::OK,
        "second turn failed: {status} {second}"
    );
    assert_cloud_turn(
        &second,
        &second_chat,
        1,
        "cloud first test",
        "cloud first answer",
    )?;
    Ok(second_chat)
}

async fn assert_locked_workspace_is_busy(
    host: &CloudHost,
    workspace_root: &Path,
    chat: &str,
    token: &str,
) -> anyhow::Result<()> {
    let lock_path = workspace_root.join(format!("{chat}.lock"));
    let lock = OpenOptions::new().read(true).write(true).open(&lock_path)?;
    lock.try_lock()
        .map_err(|error| anyhow::anyhow!("workspace lock fixture: {error}"))?;
    let (status, busy) = probe_turn(host, chat, token, "cloud follow-up test", 3).await?;
    ensure!(
        status == StatusCode::BAD_GATEWAY && busy["error"] == "hosted chat workspace busy",
        "locked workspace mismatch: {status} {busy}"
    );
    drop(lock);
    Ok(())
}

async fn assert_stale_turn_commits_nothing(
    host: &CloudHost,
    chat: &str,
    token: &str,
) -> anyhow::Result<()> {
    let (status, stale) = probe_turn(host, chat, token, "cloud follow-up test", 0).await?;
    ensure!(
        status == StatusCode::CONFLICT,
        "stale cursor: {status} {stale}"
    );
    ensure!(events(host, chat, token, 3).await?.is_empty());
    Ok(())
}

async fn cloud_workspace_case(real: &RealRuntime) -> anyhow::Result<()> {
    let fixture = CloudFixture::open(&real.host_root).await?;
    let host = fixture.start(&real.runtime).await?;
    let token = native_login(&host, NAME).await?;
    let chat = create_project_and_chat(&host, &token, "cloud project").await?;
    ensure!(events(&host, &chat, &token, 0).await?.is_empty());
    let (status, first) = probe_turn(&host, &chat, &token, "cloud first test", 0).await?;
    ensure!(status == StatusCode::OK, "first turn: {status} {first}");
    assert_cloud_turn(&first, &chat, 1, "cloud first test", "cloud first answer")?;
    assert_stale_turn_commits_nothing(&host, &chat, &token).await?;
    host.stop().await?;
    let host = fixture.start(&real.runtime).await?;
    let token = native_login(&host, NAME).await?;
    let foreign = native_login(&host, SECOND_NAME).await?;
    ensure!(
        events(&host, &chat, &token, 0).await?.as_slice() == turn_events(&first)?,
        "durable cloud replay did not survive restart"
    );
    let (status, _) = host
        .api_json(
            Method::GET,
            &format!("/api/cloud/chats/{chat}/events"),
            &foreign,
            None,
        )
        .await?;
    ensure!(status == StatusCode::NOT_FOUND, "foreign replay: {status}");
    assert_locked_workspace_is_busy(&host, &real.workspace_root, &chat, &token).await?;
    let (status, follow) = probe_turn(&host, &chat, &token, "cloud follow-up test", 3).await?;
    ensure!(
        status == StatusCode::OK,
        "follow-up failed: {status} {follow}"
    );
    assert_cloud_turn(
        &follow,
        &chat,
        4,
        "cloud follow-up test",
        "cloud follow-up answer",
    )?;
    let second_chat =
        assert_symlinked_workspace_is_refused_until_removed(&host, &real.workspace_root, &foreign)
            .await?;
    for chat_id in [&chat, &second_chat] {
        ensure!(
            std::fs::read_to_string(real.workspace_root.join(chat_id).join("durable-marker"))?
                == "chat-only",
            "cloud workspace markers are not separate"
        );
    }
    let (status, foreign_turn) = probe_turn(&host, &chat, &foreign, "cloud first test", 0).await?;
    ensure!(
        status == StatusCode::NOT_FOUND,
        "foreign turn: {status} {foreign_turn}"
    );
    cloud_admission_case(&host, &token, &foreign, &real.initial_containers).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires rootless podman and container image access"]
async fn real_podman_hosted_runtime_end_to_end() -> anyhow::Result<()> {
    let real = prepare_real_runtime().await?;
    probe_runtime_contract(&real).await?;
    cloud_workspace_case(&real).await?;
    assert_container_set(&real.initial_containers).await?;
    ensure!(
        !std::fs::read_dir(&real.workspace_root)?
            .any(|entry| entry
                .is_ok_and(|entry| entry.file_name().to_string_lossy().ends_with(".cid"))),
        "container cid files leaked in the workspace root"
    );
    Ok(())
}
