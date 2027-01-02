use std::collections::HashMap;
use std::io::Write;
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, oneshot, watch};

use crate::fake_acp_session::dispatch;
use crate::fake_acp_spec::{SaveOnStop, Scenario, Step};
use crate::fake_acp_steps::write_stderr_line;
use crate::waiting::{LONGER_THAN_A_TEST_WAITS, wait_at_most};

pub struct StepContext {
    pub prompt_text: String,
    pub task: String,
    pub session_id: String,
    pub cwd: String,
    pub model: String,
}

pub fn expand(template: &str, context: &StepContext) -> String {
    template
        .replace("{{prompt_text}}", &context.prompt_text)
        .replace("{{task}}", &context.task)
        .replace("{{session_id}}", &context.session_id)
        .replace("{{cwd}}", &context.cwd)
        .replace("{{model}}", &context.model)
}

pub(crate) fn current_model(shared: &Shared) -> String {
    shared
        .control_state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .current_model
        .clone()
}

fn variable_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

pub(crate) fn expand_variables(template: &str, vars: &HashMap<String, Value>) -> String {
    let mut output = String::new();
    let mut rest = template;
    while let Some(start) = rest.find("{{var:") {
        output.push_str(&rest[..start]);
        let after = &rest[start + 6..];
        let Some(end) = after.find("}}") else {
            output.push_str(&rest[start..]);
            return output;
        };
        let name = &after[..end];
        if let Some(value) = vars.get(name) {
            output.push_str(&variable_text(value));
        }
        rest = &after[end + 2..];
    }
    output.push_str(rest);
    output
}

fn expand_environment(template: &str) -> String {
    let mut output = String::new();
    let mut rest = template;
    while let Some(start) = rest.find("{{env:") {
        output.push_str(&rest[..start]);
        let after = &rest[start + 6..];
        let Some(end) = after.find("}}") else {
            output.push_str(&rest[start..]);
            return output;
        };
        let name = &after[..end];
        if let Ok(value) = std::env::var(name) {
            output.push_str(&value);
        }
        rest = &after[end + 2..];
    }
    output.push_str(rest);
    output
}

pub(crate) fn expand_with_vars(shared: &Shared, template: &str, context: &StepContext) -> String {
    let fixed = expand_environment(&expand(template, context));
    let vars = shared
        .vars
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    expand_variables(&fixed, &vars)
}

pub(crate) fn expand_value_with_vars(
    shared: &Shared,
    value: &Value,
    context: &StepContext,
) -> Value {
    match value {
        Value::String(template) => {
            let fixed = expand(template, context);
            if let Some(name) = fixed
                .strip_prefix("{{var:")
                .and_then(|rest| rest.strip_suffix("}}"))
            {
                let vars = shared
                    .vars
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                return vars.get(name).cloned().unwrap_or(Value::Null);
            }
            Value::String(expand_with_vars(shared, template, context))
        }
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| expand_value_with_vars(shared, item, context))
                .collect(),
        ),
        Value::Object(object) => Value::Object(
            object
                .iter()
                .map(|(key, item)| (key.clone(), expand_value_with_vars(shared, item, context)))
                .collect(),
        ),
        other => other.clone(),
    }
}

pub(crate) fn json_pointer<'a>(value: &'a Value, pointer: &str) -> Option<&'a Value> {
    if pointer.is_empty() || pointer == "/" {
        return Some(value);
    }
    let mut current = value;
    for part in pointer.strip_prefix('/')?.split('/') {
        let part = part.replace("~1", "/").replace("~0", "~");
        current = match current {
            Value::Object(object) => object.get(&part)?,
            Value::Array(items) => items.get(part.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(current)
}

pub(crate) fn extract_embedded_json(text: &str) -> Option<Value> {
    text.match_indices(['[', '{']).find_map(|(start, _)| {
        serde_json::Deserializer::from_str(&text[start..])
            .into_iter::<Value>()
            .next()
            .and_then(Result::ok)
    })
}

pub fn extract_task(text: &str) -> String {
    if let Some(rest) = text.split_once("<user_task>")
        && let Some((inner, _)) = rest.1.split_once("</user_task>")
    {
        return inner.trim().to_owned();
    }
    text.trim().to_owned()
}

#[derive(Clone)]
pub(crate) struct ControlRuntime {
    pub(crate) current_model: String,
    pub(crate) current_effort: String,
    pub(crate) current_mode: String,
}

pub(crate) enum Frame {
    Message(Value),
    RawLine(String),
}

pub(crate) struct Shared {
    pub(crate) scenario: Scenario,
    pub(crate) outgoing: mpsc::UnboundedSender<Frame>,
    pub(crate) pending: Mutex<HashMap<String, oneshot::Sender<Value>>>,
    pub(crate) cancel_watch: watch::Sender<u64>,
    pub(crate) active_session: Mutex<Option<String>>,
    pub(crate) prompt_count: AtomicUsize,
    pub(crate) initialize_count: AtomicUsize,
    pub(crate) list_pages_seen: AtomicUsize,
    pub(crate) attach_seen: AtomicUsize,
    pub(crate) cancel_count: AtomicUsize,
    pub(crate) steer_count: AtomicUsize,
    pub(crate) steer_watch: watch::Sender<u64>,
    pub(crate) in_flight: AtomicUsize,
    pub(crate) early_updates: AtomicUsize,
    pub(crate) early_outcomes: Mutex<Vec<Value>>,
    pub(crate) vars: Mutex<HashMap<String, Value>>,
    pub(crate) control_state: Mutex<ControlRuntime>,
    pub(crate) mcp_servers: Mutex<Vec<Value>>,
    pub(crate) exit_watch: watch::Sender<Option<i32>>,
    pub(crate) task: std::sync::OnceLock<String>,
}

impl Shared {
    pub(crate) fn violation(&self, message: impl AsRef<str>) {
        if let Some(path) = self.scenario.log_file.as_deref()
            && let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
        {
            let _ = writeln!(file, "{}", message.as_ref());
        }
    }

    pub(crate) fn record(&self, kind: &str, data: &Value) {
        if let Some(path) = self.scenario.records_file.as_deref()
            && let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
        {
            let mut row = json!({"kind": kind, "role": self.scenario.agent_name});
            if let (Some(target), Some(source)) = (row.as_object_mut(), data.as_object()) {
                for (key, value) in source {
                    target.insert(key.clone(), value.clone());
                }
            }
            let mut line = serde_json::to_string(&row).unwrap_or_default();
            line.push('\n');
            let _ = std::io::Write::write_all(&mut file, line.as_bytes());
        }
    }

    pub(crate) fn send(&self, message: Value) {
        self.write(Frame::Message(message));
    }

    pub(crate) fn write(&self, frame: Frame) {
        if self.outgoing.send(frame).is_err() {
            std::process::exit(0);
        }
    }

    pub(crate) fn request_exit(&self, code: i32) {
        let _ = self.exit_watch.send_replace(Some(code));
    }

    pub(crate) fn notify(&self, session: &str, update: &Value) {
        self.send(json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {"sessionId": session, "update": update},
        }));
    }

    pub(crate) fn request(
        &self,
        id: &str,
        method: &str,
        params: &Value,
    ) -> oneshot::Receiver<Value> {
        let (tx, rx) = oneshot::channel();
        self.pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(id.to_owned(), tx);
        self.send(json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        }));
        rx
    }
}

pub(crate) fn id_key(id: &Value) -> String {
    match id {
        Value::String(text) => text.clone(),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

#[expect(
    clippy::exit,
    reason = "a scripted exit code or a closed stdout ends the simulated harness process"
)]
async fn write_frames(
    mut frames: mpsc::UnboundedReceiver<Frame>,
    mut exit_code: watch::Receiver<Option<i32>>,
) {
    let mut stdout = tokio::io::stdout();
    loop {
        tokio::select! {
            received = frames.recv() => {
                let mut line = match received {
                    Some(Frame::Message(message)) => message.to_string(),
                    Some(Frame::RawLine(line)) => line,
                    None => return,
                };
                line.push('\n');
                if stdout.write_all(line.as_bytes()).await.is_err()
                    || stdout.flush().await.is_err()
                {
                    std::process::exit(0);
                }
            }
            _ = exit_code.changed() => {}
        }
        let pending_exit = { *exit_code.borrow() };
        if let Some(code) = pending_exit
            && frames.is_empty()
        {
            let _ = stdout.flush().await;
            std::process::exit(code);
        }
    }
}

pub async fn run(scenario: Scenario) {
    exit_on_refused_argument(&scenario);
    if let Some(path) = scenario.pid_file.as_deref() {
        let _ = std::fs::write(path, std::process::id().to_string());
    }
    for step in scenario.startup.clone() {
        run_startup_step(step).await;
    }
    let (tx, rx) = mpsc::unbounded_channel::<Frame>();
    let exit_watch = watch::channel(None::<i32>).0;
    let control_runtime = ControlRuntime {
        current_model: scenario.controls.current_model.clone(),
        current_effort: scenario.controls.current_effort.clone(),
        current_mode: scenario.controls.current_mode.clone(),
    };
    let shared = Arc::new(Shared {
        cancel_watch: watch::channel(0u64).0,
        scenario,
        outgoing: tx,
        pending: Mutex::new(HashMap::new()),
        active_session: Mutex::new(None),
        prompt_count: AtomicUsize::new(0),
        task: std::sync::OnceLock::new(),
        initialize_count: AtomicUsize::new(0),
        list_pages_seen: AtomicUsize::new(0),
        attach_seen: AtomicUsize::new(0),
        cancel_count: AtomicUsize::new(0),
        steer_count: AtomicUsize::new(0),
        steer_watch: watch::channel(0u64).0,
        in_flight: AtomicUsize::new(0),
        early_updates: AtomicUsize::new(0),
        early_outcomes: Mutex::new(Vec::new()),
        vars: Mutex::new(HashMap::new()),
        control_state: Mutex::new(control_runtime),
        mcp_servers: Mutex::new(Vec::new()),
        exit_watch,
    });
    check_environment(&shared);
    tokio::spawn(write_frames(rx, shared.exit_watch.subscribe()));
    if shared.scenario.open_delay_ms > 0 {
        tokio::time::sleep(std::time::Duration::from_millis(
            shared.scenario.open_delay_ms,
        ))
        .await;
    }
    let stdin = tokio::io::stdin();
    let mut reader = BufReader::new(stdin);
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line).await {
            Ok(0) | Err(_) => {
                if let Some(save) = shared.scenario.save_on_stop.as_ref() {
                    save_before_exit(save).await;
                }
                return;
            }
            Ok(_) => {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                match serde_json::from_str::<Value>(trimmed) {
                    Ok(message) => dispatch(&shared, message).await,
                    Err(_) => shared.violation(format!("invalid JSON frame: {trimmed}")),
                }
            }
        }
    }
}

#[expect(
    clippy::exit,
    reason = "a startup Exit step simulates a harness that dies before its handshake"
)]
async fn run_startup_step(step: Step) {
    match step {
        Step::Stderr { text } => {
            write_stderr_line(&text);
        }
        Step::CloseStdout => {
            close_stdout();
        }
        Step::StdoutLine { text } => {
            let _ = writeln!(std::io::stdout(), "{text}");
        }
        Step::Delay { ms } => {
            tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
        }
        Step::WaitFile { path, .. } => {
            let gate = std::path::Path::new(&path);
            let _ = wait_at_most(LONGER_THAN_A_TEST_WAITS, "the startup file", async || {
                anyhow::ensure!(gate.exists(), "{path} is missing");
                Ok(())
            })
            .await;
        }
        Step::Exit { code } => {
            std::process::exit(code);
        }
        _ => {}
    }
}

async fn save_before_exit(save: &SaveOnStop) {
    if save.needs_termination_signal {
        crate::process_control::termination_signal().await;
    }
    tokio::time::sleep(std::time::Duration::from_millis(save.save_ms)).await;
    if let Some(path) = &save.only_after_file {
        let _ = wait_at_most(
            LONGER_THAN_A_TEST_WAITS,
            "the file before the save",
            async || {
                anyhow::ensure!(std::path::Path::new(path).exists(), "{path} is missing");
                Ok(())
            },
        )
        .await;
    }
    let _ = std::fs::write(&save.file, "saved");
}

#[cfg(unix)]
pub(crate) fn close_stdout_now() {
    let _ = nix::unistd::close(1);
}

#[cfg(not(unix))]
pub(crate) fn close_stdout_now() {}

fn close_stdout() {
    close_stdout_now();
}

fn check_environment(shared: &Shared) {
    for expectation in &shared.scenario.expect_env {
        match std::env::var(&expectation.name) {
            Ok(value) if value == expectation.value => {}
            _ => shared.violation(format!(
                "registry credential was not visible inside the child: {}",
                expectation.name
            )),
        }
    }
    if let Some(expected) = shared.scenario.expect_delegation_env {
        let socket = std::env::var_os("ACPC_SUBAGENT_SOCK").is_some();
        let token = std::env::var_os("ACPC_SUBAGENT_TOKEN").is_some();
        if expected && !(socket && token) {
            shared.violation("delegation IPC environment was not injected");
        }
        if !expected && (socket || token) {
            shared.violation("delegation transport environment leaked into the harness");
        }
    }
    if shared.scenario.record_environment {
        shared.record(
            "environment",
            &json!({
                "delegation_token_present": std::env::var_os("ACPC_SUBAGENT_TOKEN").is_some(),
                "delegation_socket_present": std::env::var_os("ACPC_SUBAGENT_SOCK").is_some(),
                "delegation_shim_path_present": std::env::var("PATH").is_ok_and(|path| path.contains("acpc-worker-bin-")),
            }),
        );
    }
    if let Some(names) = &shared.scenario.record_launch_env {
        shared.record("launch", &launch_record(names));
    }
}

fn launch_record(environment_names: &[String]) -> Value {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let env: serde_json::Map<String, Value> = environment_names
        .iter()
        .map(|name| (name.clone(), json!(std::env::var(name).ok())))
        .collect();
    let files: serde_json::Map<String, Value> = args
        .iter()
        .filter_map(|path| Some((path.clone(), json!(std::fs::read_to_string(path).ok()?))))
        .collect();
    json!({"args": args, "env": env, "files": files})
}

#[expect(
    clippy::exit,
    reason = "a harness that does not know an option ends before it answers"
)]
fn exit_on_refused_argument(scenario: &Scenario) {
    let Some(refused) = scenario.refuse_argument.as_deref() else {
        return;
    };
    if std::env::args().any(|argument| argument.starts_with(refused)) {
        write_stderr_line(&format!("error: unknown option '{refused}'"));
        std::process::exit(2);
    }
}
