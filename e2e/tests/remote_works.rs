
use std::time::Duration;

use acpc_e2e::{
    acpc_world::AcpcWorld,
    fake_acp_spec::{FakeModelSpec, Scenario},
    process::CliSession,
    resolve_acpc_bin, resolve_acpc_host_bin, resolve_fake_acp_bin, workspace_root,
};
use anyhow::{Context, ensure};
use acpc_e2e::hosted_support::{
    bridge::{BridgeSocket, OWNER_EMAIL, TEST_AUTH_B64, TEST_P256_PUB_B64, VapidFixture},
    push::PushReceiver,
};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::time::{Instant, sleep, timeout};
use uuid::Uuid;

const DEADLINE: Duration = Duration::from_secs(10);
const CASE_ONE_BUDGET: Duration = Duration::from_secs(60);
const CASE_TWO_BUDGET: Duration = Duration::from_secs(120);

fn cloud_enabled() -> bool {
    if std::env::var("ACPC_E2E_CLOUD_CATALOG").ok().as_deref() == Some("1") {
        return true;
    }
    eprintln!("skipping cloud catalog test: ACPC_E2E_CLOUD_CATALOG is not 1");
    false
}

async fn api_json(
    client: &reqwest::Client,
    base: &str,
    method: Method,
    path: &str,
    token: &str,
    body: Option<&Value>,
) -> anyhow::Result<(StatusCode, Value)> {
    let mut request = client
        .request(method, format!("{base}{path}"))
        .bearer_auth(token)
        .timeout(DEADLINE);
    if let Some(body) = body {
        request = request.json(body);
    }
    let response = request.send().await?;
    let status = response.status();
    let text = response.text().await?;
    let value = serde_json::from_str(&text).unwrap_or(Value::String(text));
    Ok((status, value))
}

fn seed_demo_harness(world: &AcpcWorld) -> anyhow::Result<()> {
    let mut scenario = Scenario::v2();
    scenario.controls.models = [
        ("model-alpha", "Alpha Fast"),
        ("model-beta", "Beta Deep"),
        ("model-orchestrator", "Orchestrator"),
    ]
    .into_iter()
    .map(|(id, name)| FakeModelSpec {
        id: id.into(),
        name: name.into(),
        description: None,
    })
    .collect();
    scenario.controls.current_model = "model-alpha".into();
    let login_script = world.path("login.sh");
    std::fs::write(
        &login_script,
        "echo 'Visit https://auth.example.invalid/device and enter code: ABCD-1234'\nsleep 0.35\necho 'Authorized'\n",
    )?;
    let mut command = std::process::Command::new(resolve_acpc_bin());
    command
        .arg("--data-dir")
        .arg(&world.data_dir)
        .args(["harness", "add", "demo"])
        .arg(resolve_fake_acp_bin())
        .arg("--env")
        .arg(format!("ACPC_FAKE_SCENARIO={}", scenario.to_json()))
        .arg("--env")
        .arg("SECRET_TOKEN=do-not-leak")
        .arg("--login-command")
        .arg("sh")
        .arg("--login-arg")
        .arg(login_script.display().to_string())
        .arg("--default");
    let output = command.output()?;
    ensure!(
        output.status.success(),
        "harness add demo failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

struct LocalHost {
    _process: CliSession,
    base: String,
    client: reqwest::Client,
}

async fn launch_local_host(world: &AcpcWorld, token: &str) -> anyhow::Result<LocalHost> {
    let mut command = tokio::process::Command::new(resolve_acpc_host_bin());
    command
        .arg("--data-dir")
        .arg(&world.data_dir)
        .arg("--workspace-root")
        .arg(&world.workspace)
        .arg("--skills-dir")
        .arg(workspace_root().join("skills"))
        .args(["--port", "0"]);
    let mut process = CliSession::spawn_command(command)?;
    process.send_line(token).await?;
    process.wait_stdout("\n", 1, 10).await?;
    let stdout = process.stdout_so_far();
    let listener = stdout
        .lines()
        .find_map(|line| line.strip_prefix("Listening: http://"))
        .with_context(|| {
            format!(
                "local host did not print readiness; stderr: {}",
                process.stderr_so_far()
            )
        })?;
    ensure!(
        listener.starts_with("127.0.0.1:"),
        "invalid local listener {listener:?}"
    );
    Ok(LocalHost {
        _process: process,
        base: format!("http://{listener}"),
        client: reqwest::Client::builder().no_proxy().build()?,
    })
}

#[tokio::test]
async fn local_login_models_and_skills() -> anyhow::Result<()> {
    timeout(CASE_ONE_BUDGET, verify_local_login_models_and_skills()).await??;
    Ok(())
}

async fn verify_local_login_models_and_skills() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_demo_harness(&world)?;
    let token = "a".repeat(64);
    let host = launch_local_host(&world, &token).await?;
    let client = &host.client;
    let base = &host.base;

    let (status, skills) = api_json(client, base, Method::GET, "/api/skills", &token, None).await?;
    assert_eq!(status, StatusCode::OK, "{skills}");
    let names: Vec<&str> = skills
        .as_array()
        .context("skills was not an array")?
        .iter()
        .filter_map(|item| item["name"].as_str())
        .collect();
    assert!(
        names.contains(&"visualization") && names.contains(&"office-docs"),
        "{names:?}"
    );

    let (status, login_start) = api_json(
        client,
        base,
        Method::POST,
        "/api/harnesses/demo/login",
        &token,
        None,
    )
    .await?;
    assert_eq!(status, StatusCode::ACCEPTED, "{login_start}");
    let attempt_id = login_start["attempt_id"]
        .as_str()
        .context("missing login attempt id")?;
    let mut succeeded = false;
    for _ in 0..40 {
        let (status, polled) = api_json(
            client,
            base,
            Method::GET,
            &format!("/api/harnesses/demo/login/{attempt_id}"),
            &token,
            None,
        )
        .await?;
        assert_eq!(status, StatusCode::OK, "{polled}");
        assert!(
            !serde_json::to_string(&polled)?.contains("do-not-leak"),
            "secret env value leaked into login status: {polled}"
        );
        if polled["status"]["state"] == "succeeded" {
            succeeded = true;
            break;
        }
        sleep(Duration::from_millis(100)).await;
    }
    assert!(succeeded, "harness login did not complete");

    let (status, created) = api_json(
        client,
        base,
        Method::POST,
        "/api/sessions",
        &token,
        Some(&json!({"harness":"demo","workspace":"."})),
    )
    .await?;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let sid = created["id"].as_str().context("missing session id")?;

    let (status, empty_search) = api_json(
        client,
        base,
        Method::GET,
        &format!("/api/sessions/{sid}/models?q="),
        &token,
        None,
    )
    .await?;
    assert!(
        status == StatusCode::OK
            && empty_search["matches"]
                .as_array()
                .is_some_and(|m| m.len() == 3)
            && empty_search["total_available"] == 3,
        "{empty_search}"
    );

    let (status, found) = api_json(
        client,
        base,
        Method::GET,
        &format!("/api/sessions/{sid}/models?q=beta"),
        &token,
        None,
    )
    .await?;
    assert!(
        status == StatusCode::OK
            && found["matches"].as_array().is_some_and(|m| m.len() == 1)
            && found["matches"][0]["id"] == "model-beta",
        "{found}"
    );

    let (status, switched) = api_json(
        client,
        base,
        Method::POST,
        &format!("/api/sessions/{sid}/model"),
        &token,
        Some(&json!({"model_id":"model-beta"})),
    )
    .await?;
    assert!(
        status == StatusCode::OK && switched["model_id"] == "model-beta",
        "{status} {switched}"
    );
    Ok(())
}

#[tokio::test]
async fn hosted_bridge_push_and_projects() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    timeout(CASE_TWO_BUDGET, verify_hosted_bridge_push_and_projects()).await??;
    Ok(())
}

async fn verify_hosted_bridge_push_and_projects() -> anyhow::Result<()> {
    let root = TempDir::new()?;
    let mut pushes = PushReceiver::start().await?;
    let mut fixture = VapidFixture::open(root.path()).await?;
    let host = fixture.start().await?;

    let token = acpc_e2e::hosted_support::native_auth(&host, &mut fixture.smtp, OWNER_EMAIL).await?;

    let vapid = authed(&host, &token, "GET", "/api/push/vapid-key", None).await?;
    ensure!(
        vapid.status == StatusCode::OK
            && vapid.body == Some(json!({"public_key":TEST_P256_PUB_B64})),
        "unexpected vapid key response: {} {:?}",
        vapid.status,
        vapid.body
    );

    let subscribe = authed(
        &host,
        &token,
        "POST",
        "/api/push/subscribe",
        Some(&json!({
            "endpoint":format!("http://127.0.0.1:{}/push",pushes.port),
            "keys":{"p256dh":TEST_P256_PUB_B64,"auth":TEST_AUTH_B64},
        })),
    )
    .await?;
    ensure!(
        subscribe.status == StatusCode::CREATED,
        "push subscribe rejected with {}",
        subscribe.status
    );

    let project = authed(
        &host,
        &token,
        "POST",
        "/api/cloud/projects",
        Some(&json!({
            "title":"Architecture",
            "instructions":"Be concise",
            "default_harness":"lh",
            "default_model":"model-alpha",
        })),
    )
    .await?;
    ensure!(
        project.status == StatusCode::CREATED
            && project
                .body
                .as_ref()
                .is_some_and(|body| body["default_harness"] == "lh"),
        "project creation failed: {} {:?}",
        project.status,
        project.body
    );
    let project = project.body.context("missing project record")?;
    let pid = project["id"]
        .as_str()
        .context("missing project id")?
        .to_owned();

    let updated = authed(
        &host,
        &token,
        "PATCH",
        &format!("/api/cloud/projects/{pid}"),
        Some(&json!({
            "instructions":"Updated guidance",
            "default_harness":"codex",
            "default_model":"model-beta",
        })),
    )
    .await?;
    ensure!(
        updated.status == StatusCode::OK
            && updated
                .body
                .as_ref()
                .is_some_and(|body| body["default_harness"] == "codex"),
        "project update failed: {} {:?}",
        updated.status,
        updated.body
    );

    let added_file = authed(
        &host,
        &token,
        "POST",
        &format!("/api/cloud/projects/{pid}/files"),
        Some(&json!({"name":"notes.md","content":"# Design Notes\nKeep modules small."})),
    )
    .await?;
    ensure!(
        added_file.status == StatusCode::CREATED
            && added_file
                .body
                .as_ref()
                .is_some_and(|body| body["name"] == "notes.md"),
        "project file creation failed: {} {:?}",
        added_file.status,
        added_file.body
    );
    let files = authed(
        &host,
        &token,
        "GET",
        &format!("/api/cloud/projects/{pid}/files"),
        None,
    )
    .await?;
    ensure!(
        files.status == StatusCode::OK
            && files
                .body
                .as_ref()
                .and_then(Value::as_array)
                .is_some_and(|rows| rows.len() == 1),
        "project files mismatch: {} {:?}",
        files.status,
        files.body
    );

    let chat = authed(
        &host,
        &token,
        "POST",
        "/api/cloud/chats",
        Some(&json!({"title":"Sprint Review","project_id":pid})),
    )
    .await?;
    ensure!(
        chat.status == StatusCode::CREATED,
        "chat creation failed: {} {:?}",
        chat.status,
        chat.body
    );
    let chat = chat.body.context("missing chat record")?;
    let cid = chat["id"].as_str().context("missing chat id")?.to_owned();

    let switch = authed(
        &host,
        &token,
        "POST",
        &format!("/api/cloud/chats/{cid}/switch"),
        Some(&json!({"harness":"codex","model":"model-beta"})),
    )
    .await?;
    ensure!(
        switch.status == StatusCode::NOT_FOUND
            && switch.body == Some(Value::String("hosted runtime unavailable".into())),
        "unexpected switch response: {} {:?}",
        switch.status,
        switch.body
    );
    let rejected_events = authed(
        &host,
        &token,
        "GET",
        &format!("/api/cloud/chats/{cid}/events?after_seq=0"),
        None,
    )
    .await?;
    ensure!(
        rejected_events.status == StatusCode::OK && rejected_events.body == Some(json!([])),
        "unexpected chat events after rejected switch: {} {:?}",
        rejected_events.status,
        rejected_events.body
    );

    run_bridge_scenario(&host, &token, &mut pushes).await
}

async fn authed(
    host: &acpc_e2e::hosted_support::HostedHost,
    token: &str,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> anyhow::Result<acpc_e2e::hosted_support::RawResponse> {
    let bearer = format!("Bearer {token}");
    host.raw_request(method, path, &[("Authorization", bearer.as_str())], body)
        .await
}

async fn snapshot_at_head(
    host: &acpc_e2e::hosted_support::HostedHost,
    token: &str,
    work_id: Uuid,
    expected_head: i64,
) -> anyhow::Result<Value> {
    let deadline = Instant::now() + DEADLINE;
    let mut latest = None;
    while Instant::now() < deadline {
        let (status, snapshot) = host
            .api_json(
                Method::GET,
                &format!("/api/works/{work_id}/snapshot"),
                token,
                None,
            )
            .await?;
        latest = Some((status, snapshot.clone()));
        if status == StatusCode::OK && snapshot["head"] == expected_head {
            return Ok(snapshot);
        }
        sleep(Duration::from_millis(50)).await;
    }
    anyhow::bail!("snapshot did not reach {expected_head}: {latest:?}")
}

fn work_event(work_id: Uuid, seq: i64, kind: &str, rest: Value) -> Value {
    let mut event = json!({
        "logical_session_id":work_id,
        "seq":seq,
        "kind":kind,
    });
    if let (Some(target), Some(extra)) = (event.as_object_mut(), rest.as_object()) {
        for (key, value) in extra {
            target.insert(key.clone(), value.clone());
        }
    }
    json!({"type":"event","event":event})
}

fn agent_update_event(work_id: Uuid, seq: i64, text: &str) -> Value {
    work_event(
        work_id,
        seq,
        "agent_update",
        json!({"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":text}}}),
    )
}

async fn run_bridge_scenario(
    host: &acpc_e2e::hosted_support::HostedHost,
    token: &str,
    pushes: &mut PushReceiver,
) -> anyhow::Result<()> {
    let work_id = Uuid::new_v4();
    let perm_id = Uuid::new_v4();
    let mut bridge = BridgeSocket::connect(host, token).await?;

    bridge
        .send_json(&json!({
            "type":"register",
            "id":work_id,
            "title":"Local TUI Demo",
            "harness":"demo",
            "cwd":"/work/demo",
            "controls":{
                "models":[{"id":"model-alpha","name":"Alpha"}],
                "current_model":"model-alpha",
                "commands":[{"name":"research"}],
            },
        }))
        .await?;
    let ack = bridge.next_message().await?;
    ensure!(
        ack["type"] == "registered" && ack["work_id"] == json!(work_id),
        "unexpected bridge ack: {ack}"
    );

    let (status, works) = host
        .api_json(Method::GET, "/api/works", token, None)
        .await?;
    ensure!(
        status == StatusCode::OK
            && works.as_array().is_some_and(|rows| rows.len() == 1)
            && works[0]["id"] == json!(work_id),
        "unexpected works list: {status} {works}"
    );

    let (status, chats) = host
        .api_json(Method::GET, "/api/cloud/chats", token, None)
        .await?;
    ensure!(
        status == StatusCode::OK
            && chats
                .as_array()
                .is_some_and(|rows| rows.iter().all(|chat| chat["id"] != json!(work_id))),
        "bridged work leaked into cloud chats: {status} {chats}"
    );

    bridge
        .send_json(&work_event(
            work_id,
            1,
            "permission_requested",
            json!({"card":{
                "decision_id":perm_id,
                "title":"Run tests",
                "can_approve":true,
                "can_deny":true,
                "can_always_this_session":true,
            }}),
        ))
        .await?;

    let push = pushes.next_delivery().await?;
    ensure!(
        push.encoding == "aes128gcm",
        "unexpected push encoding: {push:?}"
    );
    ensure!(
        push.authorization.starts_with("vapid t=")
            && push.authorization.contains(TEST_P256_PUB_B64),
        "unexpected push authorization: {push:?}"
    );
    ensure!(push.body_len > 86, "push body too small: {push:?}");

    let mut prompt_received = false;
    let mut perm_received = false;

    let prompt_post = spawn_post(
        host,
        token,
        &format!("/api/works/{work_id}/prompts"),
        json!({"text":"check bridge"}),
    );
    let first = bridge.next_message().await?;
    handle_command(&bridge, &first, &mut prompt_received, &mut perm_received).await?;
    let (status, reply) = prompt_post.await??;
    ensure!(
        status == StatusCode::ACCEPTED && reply.get("turn_id").is_some(),
        "unexpected prompt reply: {status} {reply}"
    );

    let perm_post = spawn_post(
        host,
        token,
        &format!("/api/works/{work_id}/permissions/{perm_id}"),
        json!({"decision":"approve"}),
    );
    let second = bridge.next_message().await?;
    handle_command(&bridge, &second, &mut prompt_received, &mut perm_received).await?;
    let (status, perm_reply) = perm_post.await??;
    ensure!(
        status == StatusCode::OK && perm_reply["status"] == "resolved",
        "unexpected permission reply: {status} {perm_reply}"
    );
    ensure!(
        prompt_received && perm_received,
        "bridge did not receive both commands: prompt={prompt_received} perm={perm_received}"
    );

    let (status, events) = host
        .api_json(
            Method::GET,
            &format!("/api/works/{work_id}/events?after_seq=0"),
            token,
            None,
        )
        .await?;
    ensure!(
        status == StatusCode::OK
            && events.as_array().is_some_and(|rows| rows.len() == 1)
            && events[0]["seq"] == 1,
        "unexpected events: {status} {events}"
    );

    for seq in 2..4098 {
        bridge
            .send_json(&work_event(
                work_id,
                seq,
                "agent_update",
                json!({"update":{
                    "sessionUpdate":"agent_message_chunk",
                    "messageId":"long-tail",
                    "content":{"type":"text","text":format!("event {seq}")},
                }}),
            ))
            .await?;
    }

    let snapshot = snapshot_at_head(host, token, work_id, 4097).await?;
    ensure!(
        snapshot["version"] == 1 && snapshot["logical_session_id"] == json!(work_id),
        "unexpected snapshot header: {snapshot}"
    );
    ensure!(
        snapshot["floor"] == 2
            && snapshot["events"]
                .as_array()
                .is_some_and(|rows| rows.len() == 4096),
        "unexpected snapshot window: floor={} len={}",
        snapshot["floor"],
        snapshot["events"].as_array().map_or(0, Vec::len)
    );
    let rows = snapshot["events"]
        .as_array()
        .context("missing snapshot events")?;
    let first_seqs: Vec<i64> = rows
        .iter()
        .take(3)
        .filter_map(|row| row["seq"].as_i64())
        .collect();
    assert_eq!(first_seqs, [2, 3, 4]);
    let last_seqs: Vec<i64> = rows
        .iter()
        .rev()
        .take(3)
        .filter_map(|row| row["seq"].as_i64())
        .collect();
    assert_eq!(last_seqs, [4097, 4096, 4095]);
    let floor = snapshot["floor"]
        .as_i64()
        .context("missing snapshot floor")?;
    ensure!(
        rows.iter()
            .enumerate()
            .all(|(index, row)| row["seq"].as_i64() == Some(floor + index as i64)),
        "snapshot events are not contiguous from floor"
    );
    let state = snapshot["state"]
        .as_array()
        .context("missing snapshot state")?;
    let state_seqs: Vec<i64> = state.iter().filter_map(|row| row["seq"].as_i64()).collect();
    ensure!(state_seqs == [1], "unexpected snapshot state: {state:?}");
    ensure!(
        state[0]["kind"] == "permission_requested",
        "unexpected snapshot state head: {}",
        state[0]
    );

    bridge
        .send_json(&work_event(
            work_id,
            4097,
            "agent_update",
            json!({"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"duplicate"}}}),
        ))
        .await?;
    sleep(Duration::from_millis(250)).await;
    let snapshot = snapshot_at_head(host, token, work_id, 4097).await?;
    ensure!(
        !snapshot["events"]
            .as_array()
            .is_some_and(|rows| rows.iter().any(|row| {
                row["seq"] == 4097
                    && serde_json::to_string(row).is_ok_and(|text| text.contains("duplicate"))
            })),
        "duplicate sequence entered the snapshot"
    );

    bridge
        .send_json(&agent_update_event(work_id, 4098, "after duplicate"))
        .await?;
    let snapshot = snapshot_at_head(host, token, work_id, 4098).await?;
    ensure!(
        snapshot["floor"] == 3
            && snapshot["events"]
                .as_array()
                .and_then(|rows| rows.last())
                .is_some_and(|row| row["seq"] == 4098),
        "unexpected snapshot after head advance: floor={}",
        snapshot["floor"]
    );

    let (status, tail) = host
        .api_json(
            Method::GET,
            &format!("/api/works/{work_id}/events?after_seq=4097"),
            token,
            None,
        )
        .await?;
    let tail_seqs: Option<Vec<i64>> = tail
        .as_array()
        .map(|rows| rows.iter().filter_map(|row| row["seq"].as_i64()).collect());
    ensure!(
        status == StatusCode::OK && tail_seqs == Some(vec![4098]),
        "unexpected events tail: {status} {tail}"
    );
    let (status, empty) = host
        .api_json(
            Method::GET,
            &format!("/api/works/{work_id}/events?after_seq=4098"),
            token,
            None,
        )
        .await?;
    ensure!(
        status == StatusCode::OK && empty == json!([]),
        "unexpected events end: {status} {empty}"
    );

    bridge
        .send_json(&agent_update_event(work_id, 4100, "gap"))
        .await?;
    bridge.wait_closed().await?;
    let (status, after_gap) = host
        .api_json(
            Method::GET,
            &format!("/api/works/{work_id}/events?after_seq=4098"),
            token,
            None,
        )
        .await?;
    ensure!(
        status == StatusCode::OK || status == StatusCode::NOT_FOUND,
        "unexpected post-gap events status: {status} {after_gap}"
    );
    if status == StatusCode::OK {
        ensure!(
            after_gap == json!([]),
            "unexpected post-gap events: {after_gap}"
        );
    }
    Ok(())
}

async fn handle_command(
    bridge: &BridgeSocket,
    message: &Value,
    prompt_received: &mut bool,
    perm_received: &mut bool,
) -> anyhow::Result<()> {
    match message["type"].as_str() {
        Some("submit_prompt") => {
            *prompt_received = true;
            let request_id = message["request_id"].clone();
            bridge
                .send_json(&json!({
                    "type":"response",
                    "request_id":request_id,
                    "ok":true,
                    "payload":{"turn_id":Uuid::new_v4()},
                }))
                .await?;
        }
        Some("resolve_permission") => {
            *perm_received = true;
            let request_id = message["request_id"].clone();
            bridge
                .send_json(&json!({
                    "type":"response",
                    "request_id":request_id,
                    "ok":true,
                    "payload":{"status":"resolved"},
                }))
                .await?;
        }
        _ => {}
    }
    Ok(())
}

fn spawn_post(
    host: &acpc_e2e::hosted_support::HostedHost,
    token: &str,
    path: &str,
    body: Value,
) -> tokio::task::JoinHandle<anyhow::Result<(StatusCode, Value)>> {
    let client = host.client.clone();
    let url = host.url(path);
    let token = token.to_owned();
    tokio::spawn(async move {
        let response = client
            .post(url)
            .bearer_auth(token)
            .json(&body)
            .timeout(DEADLINE)
            .send()
            .await?;
        let status = response.status();
        let text = response.text().await?;
        let value = serde_json::from_str(&text).unwrap_or(Value::String(text));
        Ok((status, value))
    })
}
