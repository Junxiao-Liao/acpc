pub use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::failure_details::ShownCommand;
pub use acpc_e2e::fake_acp_spec::{
    FakeModelSpec, FakeOptionSpec, PermissionStep, PromptScript, Scenario, Step,
};
pub use acpc_e2e::pty::{PtySession, PtySessionHandle};
pub use acpc_e2e::tui_support::{
    DOWN, ENTER, ESC, RIGHT, SHIFT_TAB, UP, exit_tui, focus_row_down, press_and_wait_until,
    send_and_wait_for_the_end, type_bridge_token, wait_screen, wait_screen_clear,
    wait_until_screen,
};
pub use acpc_e2e::waiting::{wait_until, wait_until_early_answers_count};
pub use acpc_e2e::{resolve_acpc_bin, resolve_fake_acp_bin};
pub use anyhow::{Context, ensure};
pub use futures_util::{SinkExt, StreamExt};
pub use serde_json::{Value, json};
pub use std::sync::atomic::{AtomicIsize, Ordering};
pub use std::sync::{Arc, Mutex};
pub use tokio::net::TcpListener;
pub use tokio::task::JoinHandle;
pub use tokio_tungstenite::tungstenite::Message;
pub use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
pub use uuid::Uuid;
pub struct Registration {
    pub id: String,
    pub auth: String,
    pub path: String,
}
pub struct BridgeState {
    pub registrations: Mutex<Vec<Registration>>,
    pub active: AtomicIsize,
}
pub struct BridgeServer {
    pub state: Arc<BridgeState>,
    pub port: u16,
    pub task: tokio::task::JoinHandle<()>,
}
impl Drop for BridgeServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}
impl BridgeServer {
    pub async fn start() -> anyhow::Result<Self> {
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

    pub fn count(&self) -> usize {
        self.state.registrations.lock().expect("poisoned").len()
    }

    pub fn registration_ids(&self) -> Vec<String> {
        self.state
            .registrations
            .lock()
            .expect("poisoned")
            .iter()
            .map(|row| row.id.clone())
            .collect()
    }

    pub fn registrations(&self) -> Vec<(String, String, String)> {
        self.state
            .registrations
            .lock()
            .expect("poisoned")
            .iter()
            .map(|row| (row.id.clone(), row.auth.clone(), row.path.clone()))
            .collect()
    }

    pub fn active_count(&self) -> isize {
        self.state.active.load(Ordering::SeqCst)
    }
}
pub fn demo_models() -> Vec<FakeModelSpec> {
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
pub fn seed_demo_harness(world: &AcpcWorld, scenario: &Scenario) -> anyhow::Result<()> {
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
    let output = command.shown_output()?;
    ensure!(
        output.status.success(),
        "harness add main failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}
pub fn echo_scenario() -> Scenario {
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
pub async fn handle_bridge_connection(stream: tokio::net::TcpStream, state: Arc<BridgeState>) {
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
