use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{FakeModelSpec, PermissionStep, PromptScript, Scenario, Step};
use acpc_e2e::pty::{PtySession, PtySessionHandle};
use acpc_e2e::{resolve_acpc_bin, resolve_fake_acp_bin};
use anyhow::{Context, ensure};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tui_support::{DOWN, ENTER, SHIFT_TAB, UP, exit_tui, settle, wait_screen};
use uuid::Uuid;

mod tui_support;

fn demo_models() -> Vec<FakeModelSpec> {
    [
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
    .collect()
}

fn seed_demo_harness(world: &AcpcWorld, scenario: &Scenario) -> anyhow::Result<()> {
    let login_script = world.path("login.sh");
    std::fs::write(
        &login_script,
        "echo 'Visit https://auth.example.invalid/device and enter code: ABCD-1234'\nsleep 0.35\necho 'Authorized'\n",
    )?;
    let mut command = std::process::Command::new(resolve_acpc_bin());
    command
        .arg("--data-dir")
        .arg(&world.data_dir)
        .args(["harness", "add", "main"])
        .arg(resolve_fake_acp_bin())
        .arg("--env")
        .arg(format!("ACPC_FAKE_SCENARIO={}", scenario.to_json()))
        .arg("--login-command")
        .arg("sh")
        .arg("--login-arg")
        .arg(login_script.display().to_string())
        .arg("--default");
    let output = command.output()?;
    ensure!(
        output.status.success(),
        "harness add main failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

fn echo_scenario() -> Scenario {
    let mut scenario = Scenario::v2().named("pty-mock").session("pty-session");
    scenario.emit_session_new_idle = false;
    scenario.controls.models = demo_models();
    scenario.controls.current_model = "model-alpha".into();
    scenario.attach = Some(acpc_e2e::fake_acp_spec::AttachScript {
        expect_session_id: Some("pty-session".into()),
        steps: vec![
            Step::State {
                state: "idle".into(),
                stop_reason: None,
            },
            Step::Finish { stop_reason: None },
        ],
        ..acpc_e2e::fake_acp_spec::AttachScript::default()
    });
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![
            Step::Text {
                text: "echo({{model}}): {{prompt_text}}".into(),
            },
            Step::Finish { stop_reason: None },
        ],
    }];
    scenario.repeat_last_prompt = true;
    scenario
}

fn run_plain(
    world: &AcpcWorld,
    input: &str,
    timeout_secs: u64,
) -> anyhow::Result<(i32, String, String)> {
    let mut child = std::process::Command::new(resolve_acpc_bin())
        .arg("--plain")
        .arg("--cwd")
        .arg(&world.workspace)
        .arg("--data-dir")
        .arg(&world.data_dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    use std::io::Write;
    child
        .stdin
        .as_mut()
        .context("plain stdin missing")?
        .write_all(input.as_bytes())?;
    drop(child.stdin.take());
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        match child.try_wait()? {
            Some(_) => {
                let output = child.wait_with_output()?;
                return Ok((
                    output.status.code().unwrap_or(-1),
                    String::from_utf8_lossy(&output.stdout).into_owned(),
                    String::from_utf8_lossy(&output.stderr).into_owned(),
                ));
            }
            None if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            None => {
                let _ = child.kill();
                anyhow::bail!("plain mode did not exit within {timeout_secs}s");
            }
        }
    }
}

#[tokio::test]
async fn plain_features() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_demo_harness(&world, &echo_scenario())?;
    let (code, stdout, stderr) = run_plain(
        &world,
        "/model\n/model beta\n/model model-beta\n/login\nping model\n",
        30,
    )?;
    ensure!(code == 0, "plain feature check failed: {stderr}");
    ensure!(
        stderr.contains("model-alpha") && stderr.contains("model-beta"),
        "missing immediate available models on /model: {stderr}"
    );
    ensure!(
        stderr.contains("Model: model-beta"),
        "missing model switch: {stderr}"
    );
    ensure!(
        stderr.contains("https://auth.example.invalid/device"),
        "missing login URL: {stderr}"
    );
    ensure!(
        stderr.contains("ABCD-1234"),
        "missing login device code: {stderr}"
    );
    ensure!(
        stdout.contains("echo(model-beta): ping model"),
        "missing updated model response: {stdout}"
    );
    Ok(())
}

struct Registration {
    id: String,
    auth: String,
    path: String,
}

struct BridgeState {
    registrations: Mutex<Vec<Registration>>,
    active: AtomicIsize,
}

struct BridgeServer {
    state: Arc<BridgeState>,
    port: u16,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for BridgeServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl BridgeServer {
    async fn start() -> anyhow::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let state = Arc::new(BridgeState {
            registrations: Mutex::new(Vec::new()),
            active: AtomicIsize::new(0),
        });
        let server_state = Arc::clone(&state);
        let task = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    return;
                };
                tokio::spawn(handle_bridge_connection(stream, Arc::clone(&server_state)));
            }
        });
        Ok(Self { state, port, task })
    }

    fn count(&self) -> usize {
        self.state.registrations.lock().expect("poisoned").len()
    }

    fn registration_ids(&self) -> Vec<String> {
        self.state
            .registrations
            .lock()
            .expect("poisoned")
            .iter()
            .map(|row| row.id.clone())
            .collect()
    }

    fn registrations(&self) -> Vec<(String, String, String)> {
        self.state
            .registrations
            .lock()
            .expect("poisoned")
            .iter()
            .map(|row| (row.id.clone(), row.auth.clone(), row.path.clone()))
            .collect()
    }

    fn active_count(&self) -> isize {
        self.state.active.load(Ordering::SeqCst)
    }
}

async fn handle_bridge_connection(stream: tokio::net::TcpStream, state: Arc<BridgeState>) {
    let meta = Arc::new(std::sync::Mutex::new((String::new(), String::new())));
    let callback_meta = Arc::clone(&meta);
    let callback =
        move |request: &Request, response: Response| -> Result<Response, ErrorResponse> {
            let auth = request
                .headers()
                .get("authorization")
                .and_then(|value| value.to_str().ok())
                .unwrap_or("")
                .to_owned();
            let path = request.uri().path().to_owned();
            *callback_meta.lock().expect("poisoned") = (auth, path);
            Ok(response)
        };
    let Ok(mut socket) = tokio_tungstenite::accept_hdr_async(stream, callback).await else {
        return;
    };
    state.active.fetch_add(1, Ordering::SeqCst);
    while let Some(message) = socket.next().await {
        let Ok(Message::Text(text)) = message else {
            continue;
        };
        let Ok(data) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        if data.get("type").and_then(Value::as_str) == Some("register") {
            let (auth, path) = meta.lock().expect("poisoned").clone();
            state
                .registrations
                .lock()
                .expect("poisoned")
                .push(Registration {
                    id: data
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                    auth,
                    path,
                });
            let reply = json!({"type": "registered", "work_id": Uuid::new_v4().to_string()});
            if socket
                .send(Message::Text(reply.to_string().into()))
                .await
                .is_err()
            {
                break;
            }
        }
    }
    state.active.fetch_sub(1, Ordering::SeqCst);
}

async fn wait_bridge_registration(
    server: &BridgeServer,
    count: usize,
    timeout_secs: u64,
) -> anyhow::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    while Instant::now() < deadline {
        settle(200).await;
        if server.count() >= count {
            return Ok(());
        }
    }
    anyhow::bail!("bridge registrations did not reach {count}")
}

async fn wait_bridge_inactive(server: &BridgeServer, timeout_secs: u64) -> anyhow::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    while Instant::now() < deadline {
        settle(200).await;
        if server.active_count() == 0 {
            return Ok(());
        }
    }
    anyhow::bail!("bridge websocket still connected")
}

fn spawn_bridge_tui(world: &AcpcWorld) -> anyhow::Result<PtySessionHandle> {
    PtySession::spawn(
        resolve_acpc_bin().to_str().expect("UTF-8 binary"),
        &[
            "--cwd".into(),
            world.workspace.display().to_string(),
            "--data-dir".into(),
            world.data_dir.display().to_string(),
        ],
        &[],
        &world.workspace,
    )
}

async fn exit_bridge_tui(pty: PtySessionHandle, label: &str) -> anyhow::Result<()> {
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(8).await?;
    ensure!(
        outcome.status.success(),
        "{label} exited with {:?}",
        outcome.status
    );
    Ok(())
}

#[tokio::test]
async fn persistent_bridge() -> anyhow::Result<()> {
    let server = BridgeServer::start().await?;
    let origin = format!("http://127.0.0.1:{}", server.port);
    let token = "pty-bridge-token";
    let world = AcpcWorld::new();
    seed_demo_harness(&world, &echo_scenario())?;

    let pty = spawn_bridge_tui(&world)?;
    settle(800).await;
    pty.write_str("/bridge")?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Remote-Control Bridge", 8).await?;
    pty.write_str(&origin)?;
    settle(200).await;
    pty.write(DOWN)?;
    settle(200).await;
    pty.write_str(token)?;
    settle(200).await;
    pty.write(DOWN)?;
    settle(300).await;
    pty.write(ENTER)?;
    wait_bridge_registration(&server, 1, 10).await?;
    exit_bridge_tui(pty, "bridge enable TUI").await?;

    ensure!(
        server.count() == 1,
        "unexpected registrations: {:?}",
        server.registrations()
    );
    let rows = server.registrations();
    let (first_id, first_auth, first_path) = rows[0].clone();
    ensure!(
        first_auth == format!("Bearer {token}"),
        "bridge auth header wrong: {first_auth}"
    );
    ensure!(
        first_path == "/api/remote-works/connect",
        "bridge connect path wrong: {first_path}"
    );

    let connection = acpc_e2e::db_fixtures::connect(&world.data_dir).await?;
    let mut rows = connection
        .query(
            "SELECT bridge_origin, bridge_enabled FROM local_settings WHERE id = 1",
            (),
        )
        .await?;
    let row = rows.next().await?.context("local_settings row missing")?;
    let stored_origin: String = row.get(0)?;
    let enabled: i64 = row.get(1)?;
    ensure!(
        stored_origin == origin && enabled == 1,
        "bridge settings not persisted: {stored_origin} enabled={enabled}"
    );
    drop(connection);

    let token_path = world.data_dir.join("bridge_token");
    ensure!(
        token_path.exists(),
        "bridge token file missing after enable"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&token_path)?.permissions().mode() & 0o777;
        ensure!(
            mode == 0o600,
            "bridge token file permissions {mode:o} != 600"
        );
    }
    let token_text = std::fs::read_to_string(&token_path)?;
    ensure!(
        token_text.contains(token),
        "bridge token file content mismatch"
    );

    let pty = spawn_bridge_tui(&world)?;
    wait_bridge_registration(&server, 2, 10).await?;
    let startup_id = server.registration_ids()[1].clone();
    pty.write_str("/new")?;
    pty.write(ENTER)?;
    wait_bridge_registration(&server, 3, 10).await?;
    let ids = server.registration_ids();
    ensure!(
        ids[2] != startup_id,
        "/new attach reused the prior session: {ids:?}"
    );
    let new_id = ids[2].clone();
    settle(400).await;
    pty.write_str("/resume")?;
    pty.write(ENTER)?;
    settle(600).await;
    pty.write(DOWN)?;
    settle(200).await;
    pty.write(DOWN)?;
    settle(200).await;
    pty.write(ENTER)?;
    wait_bridge_registration(&server, 4, 10).await?;
    let ids = server.registration_ids();
    ensure!(
        ids[3] != new_id,
        "/resume attach kept the /new session: {ids:?}"
    );
    ensure!(
        ids[3] == first_id || ids[3] == startup_id,
        "/resume attach registered an unexpected session: {ids:?}"
    );
    settle(300).await;
    pty.write_str("/bridge")?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Remote-Control Bridge", 8).await?;
    pty.write(UP)?;
    settle(200).await;
    pty.write(ENTER)?;
    wait_bridge_inactive(&server, 5).await?;
    exit_bridge_tui(pty, "bridge lifecycle TUI").await?;

    ensure!(
        server.count() == 4,
        "unexpected registration sequence: {:?}",
        server.registration_ids()
    );

    let snapshot = world.path("db-snapshot");
    copy_dir_all(&world.data_dir, &snapshot)?;
    let connection = acpc_e2e::db_fixtures::connect(&snapshot).await?;
    let mut rows = connection
        .query("SELECT bridge_enabled FROM local_settings WHERE id = 1", ())
        .await?;
    let row = rows.next().await?.context("local_settings row missing")?;
    let enabled: i64 = row.get(0)?;
    drop(connection);
    ensure!(
        enabled == 0,
        "bridge_enabled not cleared after disable: {enabled}"
    );

    let before = server.count();
    let pty = spawn_bridge_tui(&world)?;
    settle(3000).await;
    exit_bridge_tui(pty, "disabled bridge TUI").await?;
    ensure!(
        server.count() == before,
        "bridge auto-attached even though disabled"
    );
    Ok(())
}

fn downgrade_scenario() -> Scenario {
    let mut scenario = Scenario::v1()
        .named("approval-mock")
        .session("approval-session");
    scenario.validate_prompt_shape = false;
    let permission = |id: &str, command: &str, expect: &str| {
        Step::Permission(PermissionStep {
            id: id.into(),
            title: "Update notes".into(),
            command: Some(command.into()),
            expect_outcome: Some("selected".into()),
            expect_option_id: Some(expect.into()),
            ..PermissionStep::default()
        })
    };
    scenario.prompts = vec![
        PromptScript {
            expect_text: Some("hello".into()),
            ack: None,
            steps: vec![
                permission("permission-1", "update-notes write alpha", "global"),
                Step::Text {
                    text: "stage done".into(),
                },
                Step::Finish { stop_reason: None },
            ],
        },
        PromptScript {
            expect_text: Some("again".into()),
            ack: None,
            steps: vec![
                permission("permission-2", "update-notes write beta", "once"),
                Step::Text {
                    text: "stage done".into(),
                },
                Step::Finish { stop_reason: None },
            ],
        },
    ];
    scenario
}

#[tokio::test]
async fn mode_downgrade_clears_grants() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("approval", &downgrade_scenario());
    {
        let connection = acpc_e2e::db_fixtures::connect(&world.data_dir).await?;
        let changed = connection
            .execute(
                "UPDATE local_settings SET approval_mode = 'auto' WHERE id = 1",
                (),
            )
            .await?;
        ensure!(
            changed == 1,
            "local_settings row missing for approval mode seed"
        );
    }

    let pty = PtySession::spawn(
        resolve_acpc_bin().to_str().expect("UTF-8 binary"),
        &[
            "--cwd".into(),
            world.workspace.display().to_string(),
            "--data-dir".into(),
            world.data_dir.display().to_string(),
            "--harness".into(),
            "approval".into(),
        ],
        &[],
        &world.workspace,
    )?;
    settle(800).await;
    wait_screen(&pty, "mode:Auto", 6).await?;
    pty.write_str("hello")?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Update notes", 8).await?;
    settle(300).await;
    pty.write_str("a")?;
    wait_screen(&pty, "stage done", 8).await?;
    pty.write(SHIFT_TAB)?;
    wait_screen(&pty, "mode:Bypass", 6).await?;
    pty.write(SHIFT_TAB)?;
    wait_screen(&pty, "mode:Manual", 6).await?;
    pty.write_str("again")?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Update notes", 8).await?;
    settle(300).await;
    pty.write_str("y")?;
    wait_screen(&pty, "stage done", 8).await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(8).await?;
    ensure!(
        outcome.status.success(),
        "downgrade PTY exited with {:?}",
        outcome.status
    );

    let connection = acpc_e2e::db_fixtures::connect(&world.data_dir).await?;
    let mut rows = connection
        .query("SELECT logical_session_id FROM sessions", ())
        .await?;
    let mut session_ids = Vec::new();
    while let Some(row) = rows.next().await? {
        session_ids.push(row.get::<String>(0)?);
    }
    drop(connection);
    ensure!(
        session_ids.len() == 1,
        "downgrade session rows mismatch: {session_ids:?}"
    );

    let output = std::process::Command::new(resolve_acpc_bin())
        .arg("--data-dir")
        .arg(&world.data_dir)
        .arg("--replay")
        .arg(&session_ids[0])
        .output()?;
    ensure!(
        output.status.success(),
        "downgrade replay failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let decisions: Vec<String> = stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|event| event.get("kind").and_then(Value::as_str) == Some("permission_resolved"))
        .filter_map(|event| {
            event
                .get("decision")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .collect();
    ensure!(
        decisions == ["always_this_session", "approve"],
        "downgrade decisions mismatch: {decisions:?}"
    );
    Ok(())
}

fn copy_dir_all(src: &std::path::Path, dst: &std::path::Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let target = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_all(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}
