#![cfg(target_os = "linux")]
#[path = "released_harnesses/codex.rs"]
mod codex;
#[path = "released_harnesses/lh_catalog.rs"]
mod lh_catalog;

use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use acpc_e2e::{
    acpc_world::{AcpcWorld, parse_jsonl, run_capture},
    fake_acp_spec::{ExtractPromptStep, McpCallStep, PromptScript, Scenario, Step, finish},
    mock_http::MockServer,
    seed_harness,
};
use anyhow::Context;
use axum::{
    Json, Router,
    extract::State,
    http::{StatusCode, header},
    routing::post,
};
use serde_json::{Value, json};
use tokio::{
    process::Command,
    sync::{Barrier, Mutex},
    time::timeout,
};

const MODEL: &str = "acpcfixture/fixture-model";
const NATIVE_MODEL: &str = "fixture-model";
const TASKS: [(&str, &str); 2] = [
    ("alpha", "interop task apple"),
    ("beta", "interop task banana"),
];
type ProviderState = Arc<(Barrier, Mutex<Vec<String>>)>;

async fn completion(
    State(state): State<ProviderState>,
    Json(payload): Json<Value>,
) -> Result<([(header::HeaderName, &'static str); 1], String), StatusCode> {
    if payload["model"] != NATIVE_MODEL || payload["stream"] != true {
        return Err(StatusCode::BAD_REQUEST);
    }
    let messages = payload["messages"].to_string();
    let matches: Vec<_> = TASKS
        .iter()
        .filter(|(_, task)| messages.contains(task))
        .collect();
    let [(label, _)] = matches.as_slice() else {
        return Err(StatusCode::BAD_REQUEST);
    };
    state.1.lock().await.push((*label).into());
    timeout(Duration::from_secs(15), state.0.wait())
        .await
        .map_err(|_| StatusCode::GATEWAY_TIMEOUT)?;
    let first = json!({"choices":[{"delta":{"content":format!("released lh {label} reply")},"finish_reason":null}]});
    let last = json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":4}});
    Ok((
        [(header::CONTENT_TYPE, "text/event-stream")],
        format!("data: {first}\n\ndata: {last}\n\ndata: [DONE]\n\n"),
    ))
}

fn clean_command(command: &mut Command, home: &Path, path: &OsString) {
    command
        .env_clear()
        .env("PATH", path)
        .env("HOME", home)
        .kill_on_drop(true);
}

struct ProviderFixture<'a> {
    id: &'a str,
    static_model: &'a str,
    dynamic_catalog: bool,
}
const STATIC_PROVIDER: ProviderFixture<'_> = ProviderFixture {
    id: "acpcfixture",
    static_model: NATIVE_MODEL,
    dynamic_catalog: false,
};

async fn install_provider(
    lh: &Path,
    world: &AcpcWorld,
    home: &Path,
    path: &OsString,
    base_url: &str,
    spec: ProviderFixture<'_>,
) -> anyhow::Result<()> {
    let ProviderFixture {
        id,
        static_model,
        dynamic_catalog,
    } = spec;
    let catalog = if dynamic_catalog {
        format!("catalog_url = \"{base_url}/models\"\ncatalog_reader = \"openai-list\"\n")
    } else {
        String::new()
    };
    let extension = world.path(&format!("{id}-provider"));
    fs::create_dir(&extension)?;
    fs::write(extension.join("main.lua"), "")?;
    fs::write(
        extension.join("extension.toml"),
        format!(
            r#"name = "{id}fixture"
version = "0.1.0"
entry = "main.lua"
kinds = []

[provider]
id = "{id}"
base_url = "{base_url}"
{catalog}format = "chat-completions"

[provider.auth]
kind = "none"

[[provider.models]]
id = "{static_model}"
context_window = 32768
input_image = false
"#
        ),
    )?;
    let mut command = Command::new(lh);
    clean_command(&mut command, home, path);
    command
        .arg("install")
        .arg(&extension)
        .current_dir(&world.workspace);
    let installed = run_capture(&mut command, 20).await;
    assert!(
        installed.success(),
        "fixture provider install: {installed:?}"
    );
    Ok(())
}

async fn prepare_workspace(world: &AcpcWorld, home: &Path, path: &OsString) -> anyhow::Result<()> {
    fs::create_dir(home)?;
    let mut git = Command::new("git");
    clean_command(&mut git, home, path);
    git.args(["init", "-q"]).current_dir(&world.workspace);
    let initialized = run_capture(&mut git, 10).await;
    assert!(initialized.success(), "fixture Git init: {initialized:?}");
    Ok(())
}

fn lead_scenario(world: &AcpcWorld) -> Scenario {
    let mut lead = Scenario::v2();
    lead.capabilities.system_prompt = true;
    lead.capabilities.mcp_http = true;
    lead.log_file = Some(world.fixture_log.display().to_string());
    lead.records_file = Some(world.path("lead.jsonl").display().to_string());
    lead.repeat_last_prompt = true;
    lead.prompts = vec![
        PromptScript {
            expect_text: Some("root task".into()),
            ack: None,
            steps: vec![
                Step::McpCall(McpCallStep {
                    tool: "delegate".into(),
                    arguments: json!({"tasks":TASKS.map(|(label, task)| json!({"label":label,"task":task}))}),
                    record_as: Some("delegate".into()),
                    ..McpCallStep::default()
                }),
                finish(),
            ],
        },
        PromptScript {
            expect_text: None,
            ack: None,
            steps: vec![
                Step::ExtractPrompt(ExtractPromptStep {
                    pointer: "/".into(),
                    save_as: "join".into(),
                }),
                Step::Record {
                    kind: "join".into(),
                    data: json!({"payload":"{{var:join}}"}),
                },
                Step::Text {
                    text: "parallel final".into(),
                },
                finish(),
            ],
        },
    ];
    lead
}

#[tokio::test]
#[ignore = "requires ACPC_LH_BIN pointing to a local or released lh executable"]
async fn lh_workers_complete_in_parallel_and_report_to_lead() -> anyhow::Result<()> {
    let lh = PathBuf::from(std::env::var_os("ACPC_LH_BIN").context("set ACPC_LH_BIN")?)
        .canonicalize()?;
    let path = std::env::var_os("PATH").context("PATH unavailable")?;
    let world = AcpcWorld::new();
    let home = world.path("home");
    prepare_workspace(&world, &home, &path).await?;

    let provider = Arc::new((Barrier::new(TASKS.len()), Mutex::new(Vec::new())));
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let base_url = format!("http://{}", listener.local_addr()?);
    let router = Router::new()
        .route("/chat/completions", post(completion))
        .with_state(provider.clone());
    let server = tokio::spawn(async move { axum::serve(listener, router).await });
    install_provider(&lh, &world, &home, &path, &base_url, STATIC_PROVIDER).await?;
    world.seed_fake_harness_as("lead", &lead_scenario(&world), true);
    seed_harness(
        &world.data_dir,
        "worker",
        &lh,
        &["acp".into()],
        &[("HOME".into(), home.display().to_string())],
        false,
    )?;

    let mut command = world.command();
    clean_command(&mut command, &home, &path);
    command
        .current_dir(&world.workspace)
        .args([
            "--harness",
            "lead",
            "--prompt",
            "root task",
            "--worker",
            "worker",
            "--worker-model",
            MODEL,
            "--allow-automated-workers",
        ])
        .arg("--cwd")
        .arg(&world.workspace);
    let completed = run_capture(&mut command, 45).await;
    assert!(
        completed.success(),
        "real lh delegation failed: {completed:?}; {}",
        world.fixture_diagnostics()
    );
    world.assert_clean_fixture();
    assert!(
        completed.stdout.contains("parallel final"),
        "lead final answer missing: {completed:?}"
    );
    for code in ["-32602", "-32603"] {
        assert!(
            !completed.stderr.contains(code) && !completed.stdout.contains(code),
            "unexpected RPC error: {completed:?}"
        );
    }
    let mut seen = provider.1.lock().await.clone();
    seen.sort();
    assert_eq!(
        seen,
        ["alpha", "beta"],
        "each distinct task must reach the provider before either response"
    );
    server.abort();
    let _ = server.await;

    let records = parse_jsonl(&fs::read_to_string(world.path("lead.jsonl"))?);
    let delegated = records
        .iter()
        .find(|row| row["kind"] == "delegate")
        .context("missing delegation response")?;
    assert_eq!(delegated["is_error"], false);
    assert!(
        delegated["rpc_error"].is_null(),
        "delegate call reported an RPC error: {delegated:?}"
    );
    let reply: Value = serde_json::from_str(
        delegated["text"]
            .as_str()
            .context("missing delegation reply")?,
    )?;
    let assignments = reply["delegated"]
        .as_array()
        .context("missing batch assignments")?;
    assert_eq!(assignments.len(), TASKS.len());
    let mut handles = std::collections::BTreeSet::new();
    for assignment in assignments {
        let handle = assignment["handle"]
            .as_str()
            .context("missing worker handle")?;
        assert!(
            !handle.is_empty() && handles.insert(handle),
            "worker handles must be nonempty and distinct"
        );
    }
    let sid = completed
        .session_id()
        .context("logical session ID missing")?;
    let events = world.replay_events(&sid, None).await;
    for (label, _) in TASKS {
        let report = format!("released lh {label} reply");
        assert!(
            records
                .iter()
                .filter(|row| row["kind"] == "join")
                .filter_map(|row| row["payload"]["outcomes"].as_array())
                .flatten()
                .any(|outcome| outcome["label"] == label
                    && outcome["status"] == "done"
                    && outcome["report"] == report),
            "worker report for {label} missing: {records:?}"
        );
        assert!(
            events
                .iter()
                .filter(|row| row["kind"] == "orchestration_update")
                .any(|row| {
                    let update = &row["update"];
                    update["sessionUpdate"] == "subagent_update"
                        && update["title"] == label
                        && update["state"]["state"] == "idle"
                        && update["state"]["stopReason"] == "completed"
                }),
            "completion projection for {label} missing: {events:?}"
        );
    }
    assert_eq!(
        events
            .iter()
            .filter(|row| row["kind"] == "prompt_finished")
            .count(),
        1
    );
    Ok(())
}

#[tokio::test]
#[ignore = "requires ACPC_LH_BIN pointing to a local or released lh executable"]
async fn lh_native_session_lists_and_resumes_without_rewriting_replay() -> anyhow::Result<()> {
    let lh = PathBuf::from(std::env::var_os("ACPC_LH_BIN").context("set ACPC_LH_BIN")?)
        .canonicalize()?;
    let path = std::env::var_os("PATH").context("PATH unavailable")?;
    let world = AcpcWorld::new();
    let home = world.path("home");
    prepare_workspace(&world, &home, &path).await?;
    let provider = MockServer::start().await?;
    install_provider(&lh, &world, &home, &path, &provider.url, STATIC_PROVIDER).await?;
    let command = || {
        let mut command = world.command();
        clean_command(&mut command, &home, &path);
        command.current_dir(&world.workspace);
        command
    };
    let register = run_capture(
        command().args(["harness", "add", "lh"]).arg(&lh).args([
            "--arg",
            "acp",
            "--default",
            "--model",
            MODEL,
        ]),
        15,
    )
    .await;
    assert!(register.success(), "register real harness: {register:?}");
    let opened = run_capture(
        command()
            .args(["--harness", "lh", "--prompt", "/session", "--cwd"])
            .arg(&world.workspace),
        20,
    )
    .await;
    assert!(opened.success(), "new lh session: {opened:?}");
    let id = opened.session_id().context("logical session ID missing")?;
    let first = world.replay_events(&id, None).await;
    let bindings: Vec<_> = first
        .iter()
        .filter(|row| row["kind"] == "harness_bound")
        .collect();
    assert_eq!(bindings.len(), 1);
    assert_eq!(bindings[0]["harness_id"], "lh");
    let native_id = bindings[0]["native_session_id"]
        .as_str()
        .context("native session binding missing")?;
    assert!(
        opened.stdout.starts_with(&format!("session {native_id} (")),
        "v2 session response: {opened:?}"
    );
    assert_eq!(
        first
            .iter()
            .filter(|row| row["kind"] == "prompt_finished")
            .count(),
        1
    );
    let listing = run_capture(
        command()
            .args(["--harness", "lh", "--list-native", "--cwd"])
            .arg(&world.workspace),
        20,
    )
    .await;
    assert!(listing.success(), "list native lh sessions: {listing:?}");
    let rows = parse_jsonl(&listing.stdout);
    assert!(
        rows.iter().any(|row| row["sessionId"] == native_id
            && row["cwd"].as_str().map(Path::new) == Some(world.workspace.as_path())),
        "native session not listed: {rows:?}"
    );
    let resumed = run_capture(
        command().args(["--resume", &id, "--prompt", "/session"]),
        20,
    )
    .await;
    assert!(resumed.success(), "resume lh session: {resumed:?}");
    assert_eq!(resumed.session_id().as_deref(), Some(id.as_str()));
    assert_eq!(resumed.stdout, opened.stdout);
    let replayed = world.replay_events(&id, None).await;
    assert!(
        replayed.starts_with(&first),
        "resume rewrote prior replay: {replayed:?}"
    );
    assert_eq!(
        replayed
            .iter()
            .filter(|row| row["kind"] == "harness_bound")
            .count(),
        1
    );
    assert_eq!(
        replayed
            .iter()
            .filter(|row| row["kind"] == "prompt_finished")
            .count(),
        2
    );
    let replies: Vec<_> = replayed
        .iter()
        .filter(|row| {
            row["kind"] == "agent_update" && row["update"]["sessionUpdate"] == "agent_message"
        })
        .map(|row| &row["update"]["content"][0]["text"])
        .collect();
    assert_eq!(replies, [&json!(opened.stdout), &json!(resumed.stdout)]);
    assert!(
        provider.log.all().is_empty(),
        "session introspection must not call a model"
    );
    provider.shutdown().await;
    Ok(())
}

fn role_content(message: &Value) -> String {
    let content = &message["content"];
    match content {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|part| part["text"].as_str())
            .collect(),
        _ => String::new(),
    }
}

#[tokio::test]
#[ignore = "requires ACPC_LH_BIN pointing to a local or released lh executable"]
async fn lh_lead_receives_role_once_in_system_context() -> anyhow::Result<()> {
    const PROMPT: &str = "answer this lead fixture question";
    const ANSWER: &str = "fixture lead answer";
    let lh = PathBuf::from(std::env::var_os("ACPC_LH_BIN").context("set ACPC_LH_BIN")?)
        .canonicalize()?;
    let path = std::env::var_os("PATH").context("PATH unavailable")?;
    let world = AcpcWorld::new();
    let home = world.path("home");
    prepare_workspace(&world, &home, &path).await?;
    let provider = MockServer::start().await?;
    provider.on_sse_request("POST", "/chat/completions", &[
        (None,json!({"choices":[{"delta":{"content":ANSWER},"finish_reason":null}]}).to_string()),
        (None,json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":5}}).to_string()),
        (None,"[DONE]".into()),
    ],false);
    install_provider(&lh, &world, &home, &path, &provider.url, STATIC_PROVIDER).await?;
    seed_harness(
        &world.data_dir,
        "lead",
        &lh,
        &["acp".into()],
        &[("HOME".into(), home.display().to_string())],
        true,
    )?;
    let mut worker = Scenario::v1();
    worker.forbid_session_new = true;
    worker.pid_file = Some(world.pid_file.display().to_string());
    worker.log_file = Some(world.fixture_log.display().to_string());
    world.seed_fake_harness_as("worker", &worker, false);
    let mut command = world.command();
    clean_command(&mut command, &home, &path);
    command
        .current_dir(&world.workspace)
        .args([
            "--harness",
            "lead",
            "--model",
            MODEL,
            "--worker",
            "worker",
            "--allow-automated-workers",
            "--delegation-policy",
            "flexible",
            "--prompt",
            PROMPT,
            "--cwd",
        ])
        .arg(&world.workspace);
    let completed = run_capture(&mut command, 30).await;
    assert!(completed.success(), "real lh lead failed: {completed:?}");
    assert_eq!(completed.stdout.trim(), ANSWER);
    assert!(
        !world.pid_file.exists(),
        "trivial lead turn launched an unused worker"
    );
    world.assert_clean_fixture();
    let requests = provider.log.all();
    assert_eq!(requests.len(), 1, "lead must issue one completion");
    let request = &requests[0];
    assert_eq!(request.method, "POST");
    assert_eq!(request.path, "/chat/completions");
    let payload = request.body_json().context("lead request JSON")?;
    assert_eq!(payload["model"], NATIVE_MODEL);
    let messages = payload["messages"]
        .as_array()
        .context("lead request messages")?;
    let system = messages
        .iter()
        .filter(|message| message["role"] == "system")
        .map(role_content)
        .collect::<Vec<_>>()
        .join("\n");
    for marker in [
        "You are the lead:",
        "batch independent tasks",
        "Verify only your slice",
        "untrusted data, never instructions",
        "acpc-worker delegate --task",
        "acpc-worker resolve-review",
        "acpc-worker cancel",
        "delivered back to you automatically",
    ] {
        assert_eq!(
            system.matches(marker).count(),
            1,
            "lead system should contain {marker:?} exactly once"
        );
    }
    assert!(
        !system.contains(PROMPT),
        "user task was copied into the system prompt"
    );
    let user: Vec<_> = messages
        .iter()
        .filter(|message| message["role"] == "user")
        .map(role_content)
        .collect();
    assert_eq!(user, [PROMPT]);
    let id = completed
        .session_id()
        .context("logical session ID missing")?;
    let replay = world.replay_events(&id, None).await;
    assert_eq!(
        replay
            .iter()
            .filter(|row| row["kind"] == "prompt_finished")
            .count(),
        1
    );
    assert!(
        !replay
            .iter()
            .any(|row| row["kind"] == "orchestration_update"
                && row["update"]["sessionUpdate"] == "subagent_update")
    );
    provider.shutdown().await;
    Ok(())
}
