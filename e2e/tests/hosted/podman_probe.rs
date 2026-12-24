#![cfg(target_os = "linux")]

use std::collections::BTreeSet;
use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::time::Duration;

use acpc_e2e::deploy_support::run_output;
use acpc_e2e::hosted_support::cloud_runtime::{
    CloudFixture, events, native_login, post_turn, spawn_post_turn,
};
use acpc_e2e::hosted_support::{EMAIL, SECOND_EMAIL};
use acpc_e2e::{resolve_acpc_host_bin, target_binary};
use anyhow::{Context, ensure};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::process::Command;
use tokio::time::{Instant, timeout};

const IMAGE_TAG: &str = "localhost/acpc-hosted-runtime-e2e";
const LONG_TURN: Duration = Duration::from_secs(60);

struct ImageGuard {
    tag: String,
}

impl Drop for ImageGuard {
    fn drop(&mut self) {
        let _ = std::process::Command::new("podman")
            .args(["image", "rm", "--force", "--ignore", &self.tag])
            .output();
    }
}

struct RealRuntime {
    _root: TempDir,
    host_root: PathBuf,
    workspace_root: PathBuf,
    runtime: PathBuf,
    initial_containers: BTreeSet<String>,
    _image: ImageGuard,
}

async fn podman(args: Vec<String>) -> anyhow::Result<std::process::Output> {
    let mut command = Command::new("podman");
    command.args(args);
    Ok(timeout(Duration::from_secs(30), run_output(&mut command))
        .await
        .context("podman command timed out")??)
}

async fn podman_ok(args: Vec<String>, label: &str) -> anyhow::Result<String> {
    let output = podman(args).await?;
    ensure!(
        output.status.success(),
        "{label} failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn find_podman() -> anyhow::Result<PathBuf> {
    for directory in std::env::split_paths(&std::env::var_os("PATH").context("PATH unavailable")?) {
        let candidate = directory.join("podman");
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    anyhow::bail!("podman is not installed")
}

async fn hosted_containers() -> anyhow::Result<BTreeSet<String>> {
    let output = podman_ok(
        vec![
            "ps".into(),
            "-aq".into(),
            "--filter".into(),
            "label=io.acpc.role=hosted".into(),
        ],
        "hosted container listing",
    )
    .await?;
    Ok(output.lines().map(str::to_owned).collect())
}

async fn require_rootless_podman() -> anyhow::Result<()> {
    let rootless = podman_ok(
        vec![
            "info".into(),
            "--format".into(),
            "{{.Host.Security.Rootless}}".into(),
        ],
        "podman rootless probe",
    )
    .await?;
    ensure!(rootless.trim() == "true", "rootless Podman is unavailable");
    Ok(())
}

async fn build_agent_image(root: &Path) -> anyhow::Result<(String, ImageGuard)> {
    let context = root.join("image");
    std::fs::create_dir(&context)?;
    std::fs::copy(target_binary("hosted_agent"), context.join("hosted-agent"))?;
    std::fs::write(
        context.join("Containerfile"),
        "FROM docker.io/library/debian:trixie-slim\nCOPY --chmod=0755 hosted-agent /usr/local/bin/hosted-agent\n",
    )?;
    let tag = format!("{IMAGE_TAG}:{}", uuid::Uuid::new_v4().simple());
    podman_ok(
        vec![
            "build".into(),
            "--pull-missing".into(),
            "--tag".into(),
            tag.clone(),
            context.display().to_string(),
        ],
        "hosted fixture image build",
    )
    .await?;
    let id = podman_ok(
        vec![
            "image".into(),
            "inspect".into(),
            tag.clone(),
            "--format".into(),
            "{{.Id}}".into(),
        ],
        "hosted fixture image inspect",
    )
    .await?;
    let id = id.trim().to_owned();
    ensure!(
        id.strip_prefix("sha256:")
            .is_some_and(|digest| digest.len() == 64
                && digest.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))),
        "fixture image ID is not a pinned sha256 digest: {id}"
    );
    Ok((id, ImageGuard { tag }))
}

fn write_runtime(
    path: &Path,
    podman: &Path,
    image: &str,
    command: &str,
    args: &[&str],
    workspace_root: Option<&Path>,
) -> anyhow::Result<()> {
    let mut config = json!({
        "podman":podman,
        "image":image,
        "command":command,
        "args":args,
    });
    if let Some(root) = workspace_root {
        config["workspace_root"] = json!(root);
        config["default_target"] = json!("fixture");
        config["targets"] = json!({
            "fixture":{
                "image":image,
                "command":command,
                "args":args,
                "default_model":"fixture-model",
                "models":{
                    "fixture-model":{"tokenizer":"cl100k_base","context_tokens":16384,"reserve_tokens":2048}
                }
            }
        });
    }
    std::fs::write(path, serde_json::to_vec(&config)?)?;
    Ok(())
}

async fn prepare_real_runtime() -> anyhow::Result<RealRuntime> {
    require_rootless_podman().await?;
    let podman = find_podman()?;
    let root = tempfile::tempdir()?;
    let (image, guard) = build_agent_image(root.path()).await?;
    let workspace_root = root.path().join("workspaces");
    std::fs::create_dir(&workspace_root)?;
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&workspace_root, std::fs::Permissions::from_mode(0o700))?;
    let workspace_root = workspace_root.canonicalize()?;
    let runtime = root.path().join("runtime.json");
    write_runtime(
        &runtime,
        &podman,
        &image,
        "/usr/local/bin/hosted-agent",
        &["--require-isolation"],
        Some(&workspace_root),
    )?;
    let host_root = root.path().join("host-state");
    std::fs::create_dir(&host_root)?;
    let initial_containers = hosted_containers().await?;
    Ok(RealRuntime {
        _root: root,
        host_root,
        workspace_root,
        runtime,
        initial_containers,
        _image: guard,
    })
}

async fn assert_container_set(expected: &BTreeSet<String>) -> anyhow::Result<()> {
    let actual = hosted_containers().await?;
    ensure!(
        &actual == expected,
        "hosted runtime container set changed: initial={expected:?} actual={actual:?}"
    );
    Ok(())
}

async fn probe_runtime_contract(real: &RealRuntime) -> anyhow::Result<()> {
    let output = timeout(
        Duration::from_secs(30),
        Command::new(resolve_acpc_host_bin())
            .arg("--check-hosted-runtime")
            .arg(&real.runtime)
            .env("ACPC_HOST_TEST_SENTINEL", "host-only-test-value")
            .output(),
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
    let image = serde_json::from_str::<Value>(&std::fs::read_to_string(&real.runtime)?)?
        ["image"]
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
        None,
    )?;
    let output = timeout(
        Duration::from_secs(20),
        Command::new(resolve_acpc_host_bin())
            .arg("--check-hosted-runtime")
            .arg(&false_config)
            .output(),
    )
    .await??;
    ensure!(
        !output.status.success()
            && String::from_utf8_lossy(&output.stderr).contains("rootless Podman is unavailable"),
        "non-rootless probe mismatch: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let early_config = root.join("early-runtime.json");
    write_runtime(&early_config, &podman, &image, "/usr/bin/false", &[], None)?;
    let output = timeout(
        Duration::from_secs(20),
        Command::new(resolve_acpc_host_bin())
            .arg("--check-hosted-runtime")
            .arg(&early_config)
            .output(),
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
    host: &acpc_e2e::hosted_support::cloud_runtime::CloudHost,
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
    ensure!(status == StatusCode::CREATED, "project create: {status} {project}");
    let (status, chat) = host
        .api_json(
            Method::POST,
            "/api/cloud/chats",
            token,
            Some(&json!({"title":title,"project_id":project["id"]})),
        )
        .await?;
    ensure!(status == StatusCode::CREATED, "chat create: {status} {chat}");
    chat["id"].as_str().map(str::to_owned).context("chat id missing")
}

async fn wait_for_held_turn(
    initial: &BTreeSet<String>,
    handle: &tokio::task::JoinHandle<anyhow::Result<(StatusCode, Value)>>,
) -> anyhow::Result<String> {
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        ensure!(!handle.is_finished(), "held turn returned before its gate");
        let started: Vec<_> = hosted_containers().await?.difference(initial).cloned().collect();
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

async fn cloud_admission_case(
    host: &acpc_e2e::hosted_support::cloud_runtime::CloudHost,
    token: &str,
    foreign: &str,
    initial: &BTreeSet<String>,
) -> anyhow::Result<()> {
    let held = create_project_and_chat(host, token, "held chat").await?;
    let other = create_project_and_chat(host, token, "independent chat").await?;
    let mut pending = spawn_post_turn(host, &held, token, "cloud held test", 0, None, LONG_TURN);
    let container = wait_for_held_turn(initial, &pending).await?;
    let release = async {
        let (status, busy) = post_turn(
            host,
            &held,
            token,
            "cloud first test",
            0,
            None,
            LONG_TURN,
        )
        .await?;
        ensure!(
            status == StatusCode::CONFLICT && busy == json!("cloud chat turn already running"),
            "busy admission mismatch: {status} {busy}"
        );
        let (status, inaccessible) =
            post_turn(host, &held, foreign, "cloud first test", 0, None, LONG_TURN).await?;
        ensure!(status == StatusCode::NOT_FOUND, "foreign admission: {status}");
        ensure!(events(host, &held, token, 0).await?.is_empty());
        let (status, independent) =
            post_turn(host, &other, token, "cloud first test", 0, None, LONG_TURN).await?;
        ensure!(status == StatusCode::OK, "independent turn: {status} {independent}");
        assert_cloud_turn(&independent, &other, 1, "cloud first test", "cloud first answer")?;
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
    ensure!(released.status.success(), "held turn release failed");
    admission?;
    let (status, body) = timeout(Duration::from_secs(30), &mut pending)
        .await
        .context("held turn did not finish")???;
    ensure!(status == StatusCode::OK, "held turn failed: {status} {body}");
    assert_cloud_turn(&body, &held, 1, "cloud held test", "cloud held answer")?;
    ensure!(events(host, &held, token, 0).await?.as_slice() == turn_events(&body)?);
    let (status, stale) = post_turn(
        host,
        &held,
        token,
        "cloud first test",
        0,
        None,
        LONG_TURN,
    )
    .await?;
    ensure!(
        status == StatusCode::CONFLICT && stale == json!("cloud chat cursor changed"),
        "stale admission mismatch: {status} {stale}"
    );
    let (status, failure) = post_turn(
        host,
        &held,
        token,
        "cloud failing test",
        3,
        None,
        LONG_TURN,
    )
    .await?;
    ensure!(status == StatusCode::BAD_GATEWAY, "failure status: {status} {failure}");
    ensure!(events(host, &held, token, 3).await?.is_empty());
    let (status, retry) = post_turn(
        host,
        &held,
        token,
        "cloud retry test",
        3,
        None,
        LONG_TURN,
    )
    .await?;
    ensure!(status == StatusCode::OK, "retry failed: {status} {retry}");
    assert_cloud_turn(&retry, &held, 4, "cloud retry test", "cloud retry answer")
}

async fn cloud_workspace_case(real: &RealRuntime) -> anyhow::Result<()> {
    let mut fixture = CloudFixture::open(&real.host_root).await?;
    let host = fixture.start(&real.runtime).await?;
    let token = native_login(&host, &mut fixture.smtp, EMAIL).await?;
    let chat = create_project_and_chat(&host, &token, "cloud project").await?;
    ensure!(events(&host, &chat, &token, 0).await?.is_empty());
    let (status, first) = post_turn(
        &host,
        &chat,
        &token,
        "cloud first test",
        0,
        None,
        LONG_TURN,
    )
    .await?;
    ensure!(status == StatusCode::OK, "first turn: {status} {first}");
    assert_cloud_turn(&first, &chat, 1, "cloud first test", "cloud first answer")?;
    let (status, stale) = post_turn(
        &host,
        &chat,
        &token,
        "cloud follow-up test",
        0,
        None,
        LONG_TURN,
    )
    .await?;
    ensure!(status == StatusCode::CONFLICT, "stale cursor: {status} {stale}");
    let (status, failure) = post_turn(
        &host,
        &chat,
        &token,
        "cloud failing test",
        3,
        None,
        LONG_TURN,
    )
    .await?;
    ensure!(status == StatusCode::BAD_GATEWAY, "failure status: {status} {failure}");
    ensure!(events(&host, &chat, &token, 3).await?.is_empty());
    host.stop().await?;
    let host = fixture.start(&real.runtime).await?;
    let token = native_login(&host, &mut fixture.smtp, EMAIL).await?;
    let foreign = native_login(&host, &mut fixture.smtp, SECOND_EMAIL).await?;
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
    let lock_path = real.workspace_root.join(format!("{chat}.lock"));
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&lock_path)?;
    lock.try_lock().map_err(|error| anyhow::anyhow!("workspace lock fixture: {error}"))?;
    let (status, busy) = post_turn(
        &host,
        &chat,
        &token,
        "cloud follow-up test",
        3,
        None,
        LONG_TURN,
    )
    .await?;
    ensure!(
        status == StatusCode::CONFLICT && busy == json!("hosted chat workspace busy"),
        "locked workspace mismatch: {status} {busy}"
    );
    drop(lock);
    let (status, follow) = post_turn(
        &host,
        &chat,
        &token,
        "cloud follow-up test",
        3,
        None,
        LONG_TURN,
    )
    .await?;
    ensure!(status == StatusCode::OK, "follow-up failed: {status} {follow}");
    assert_cloud_turn(&follow, &chat, 4, "cloud follow-up test", "cloud follow-up answer")?;
    let second_chat = create_project_and_chat(&host, &foreign, "second cloud chat").await?;
    let sibling = real.workspace_root.join("sibling-fixture");
    std::fs::create_dir(&sibling)?;
    std::fs::write(sibling.join("durable-marker"), "chat-only")?;
    let symlink = real.workspace_root.join(&second_chat);
    std::os::unix::fs::symlink(&sibling, &symlink)?;
    let (status, rejected) = post_turn(
        &host,
        &second_chat,
        &foreign,
        "cloud first test",
        0,
        None,
        LONG_TURN,
    )
    .await?;
    ensure!(
        status == StatusCode::SERVICE_UNAVAILABLE,
        "symlinked workspace status: {status} {rejected}"
    );
    ensure!(events(&host, &second_chat, &foreign, 0).await?.is_empty());
    std::fs::remove_file(&symlink)?;
    let (status, second) = post_turn(
        &host,
        &second_chat,
        &foreign,
        "cloud first test",
        0,
        None,
        LONG_TURN,
    )
    .await?;
    ensure!(status == StatusCode::OK, "second turn failed: {status} {second}");
    assert_cloud_turn(&second, &second_chat, 1, "cloud first test", "cloud first answer")?;
    for chat_id in [&chat, &second_chat] {
        ensure!(
            std::fs::read_to_string(real.workspace_root.join(chat_id).join("durable-marker"))?
                == "chat-only",
            "cloud workspace markers are not separate"
        );
    }
    let (status, foreign_turn) = post_turn(
        &host,
        &chat,
        &foreign,
        "cloud first test",
        0,
        None,
        LONG_TURN,
    )
    .await?;
    ensure!(status == StatusCode::NOT_FOUND, "foreign turn: {status} {foreign_turn}");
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
            .any(|entry| entry.is_ok_and(|entry| entry.file_name().to_string_lossy().ends_with(".cid"))),
        "container cid files leaked in the workspace root"
    );
    Ok(())
}
