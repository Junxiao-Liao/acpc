use std::collections::HashMap;
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::{mpsc, oneshot, watch};

use crate::fake_acp_spec::{FakeVersion, Scenario, Step};

pub struct StepContext {
    pub prompt_text: String,
    pub task: String,
    pub session_id: String,
    pub cwd: String,
}

pub fn expand(template: &str, context: &StepContext) -> String {
    template
        .replace("{{prompt_text}}", &context.prompt_text)
        .replace("{{task}}", &context.task)
        .replace("{{session_id}}", &context.session_id)
        .replace("{{cwd}}", &context.cwd)
}

pub fn extract_task(text: &str) -> String {
    if let Some(rest) = text.split_once("<user_task>")
        && let Some((inner, _)) = rest.1.split_once("</user_task>")
    {
        return inner.trim().to_owned();
    }
    text.trim().to_owned()
}

pub(crate) struct Shared {
    pub(crate) scenario: Scenario,
    pub(crate) outgoing: mpsc::UnboundedSender<Value>,
    pub(crate) pending: Mutex<HashMap<String, oneshot::Sender<Value>>>,
    pub(crate) cancel_watch: watch::Sender<u64>,
    pub(crate) active_session: Mutex<Option<String>>,
    pub(crate) prompt_count: AtomicUsize,
    pub(crate) initialize_count: AtomicUsize,
    pub(crate) list_pages_seen: AtomicUsize,
    pub(crate) attach_seen: AtomicUsize,
    pub(crate) cancel_count: AtomicUsize,
    pub(crate) in_flight: AtomicUsize,
    pub(crate) vars: Mutex<HashMap<String, String>>,
    pub(crate) mcp_servers: Mutex<Vec<Value>>,
    pub(crate) exit_watch: watch::Sender<Option<i32>>,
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

    pub(crate) fn record(&self, kind: &str, data: Value) {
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
            let _ = writeln!(file, "{}", serde_json::to_string(&row).unwrap_or_default());
        }
    }

    pub(crate) fn send(&self, message: Value) {
        if self.outgoing.send(message).is_err() {
            std::process::exit(0);
        }
    }

    pub(crate) fn request_exit(&self, code: i32) {
        let _ = self.exit_watch.send_replace(Some(code));
    }

    pub(crate) fn notify(&self, session: &str, update: Value) {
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
        params: Value,
    ) -> oneshot::Receiver<Value> {
        let (tx, rx) = oneshot::channel();
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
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

fn id_key(id: &Value) -> String {
    match id {
        Value::String(text) => text.clone(),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

pub async fn run(scenario: Scenario) {
    for step in scenario.startup.clone() {
        run_startup_step(step).await;
    }
    let (tx, mut rx) = mpsc::unbounded_channel::<Value>();
    let exit_watch = watch::channel(None::<i32>).0;
    let shared = Arc::new(Shared {
        cancel_watch: watch::channel(0u64).0,
        scenario,
        outgoing: tx,
        pending: Mutex::new(HashMap::new()),
        active_session: Mutex::new(None),
        prompt_count: AtomicUsize::new(0),
        initialize_count: AtomicUsize::new(0),
        list_pages_seen: AtomicUsize::new(0),
        attach_seen: AtomicUsize::new(0),
        cancel_count: AtomicUsize::new(0),
        in_flight: AtomicUsize::new(0),
        vars: Mutex::new(HashMap::new()),
        mcp_servers: Mutex::new(Vec::new()),
        exit_watch,
    });
    check_environment(&shared);
    let mut exit_receiver = shared.exit_watch.subscribe();
    tokio::spawn(async move {
        use tokio::io::AsyncWriteExt;
        let mut stdout = tokio::io::stdout();
        loop {
            tokio::select! {
                received = rx.recv() => {
                    match received {
                        Some(message) => {
                            let mut line = serde_json::to_string(&message).unwrap_or_default();
                            line.push('\n');
                            if stdout.write_all(line.as_bytes()).await.is_err() || stdout.flush().await.is_err() {
                                std::process::exit(0);
                            }
                        }
                        None => return,
                    }
                }
                _ = exit_receiver.changed() => {}
            }
            let pending_exit = { *exit_receiver.borrow() };
            if let Some(code) = pending_exit
                && rx.is_empty()
            {
                let _ = stdout.flush().await;
                std::process::exit(code);
            }
        }
    });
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
            Ok(0) | Err(_) => return,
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

async fn run_startup_step(step: Step) {
    match step {
        Step::Stderr { text } => {
            eprintln!("{text}");
        }
        Step::CloseStdout => {
            close_stdout();
        }
        Step::Delay { ms } => {
            tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
        }
        Step::Exit { code } => {
            std::process::exit(code);
        }
        _ => {}
    }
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
    if let Some(path) = shared.scenario.pid_file.as_deref() {
        let _ = std::fs::write(path, std::process::id().to_string());
    }
}

async fn dispatch(shared: &Arc<Shared>, message: Value) {
    let method = message
        .get("method")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let id = message.get("id").cloned();
    let params = message.get("params").cloned().unwrap_or_else(|| json!({}));
    if method.is_none() {
        if let Some(id) = id {
            let key = id_key(&id);
            let sender = shared
                .pending
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .remove(&key);
            if let Some(sender) = sender {
                let _ = sender.send(message);
            }
        }
        return;
    }
    let method = method.unwrap_or_default();
    match method.as_str() {
        "initialize" => handle_initialize(shared, id, params).await,
        "session/new" => handle_session_new(shared, id, params).await,
        "session/list" => handle_session_list(shared, id, params).await,
        "session/load" | "session/resume" => handle_attach(shared, id, params, &method),
        "session/prompt" => handle_prompt(shared, id, params),
        "session/cancel" => handle_cancel(shared, id, &params),
        _ => {}
    }
}

async fn handle_initialize(shared: &Arc<Shared>, id: Option<Value>, params: Value) {
    let count = shared.initialize_count.fetch_add(1, Ordering::SeqCst) + 1;
    if count != 1 {
        shared.violation("initialize was sent more than once");
    }
    if shared.scenario.validate_initialize_hybrid {
        validate_hybrid_initialize(shared, &params);
    }
    if let Some(expectation) = shared.scenario.expect_elicitation_capability {
        let elicitation = params
            .get("capabilities")
            .and_then(|caps| caps.get("elicitation"));
        let advertised = elicitation == Some(&json!({"form":{}}));
        if expectation && !advertised {
            shared.violation(format!(
                "interactive initialize elicitation mismatch: {elicitation:?}"
            ));
        }
        if !expectation && elicitation.is_some() {
            shared.violation(format!(
                "headless initialize advertised elicitation: {elicitation:?}"
            ));
        }
    }
    let Some(id) = id else { return };
    let result = initialize_result(&shared.scenario);
    shared.send(json!({"jsonrpc": "2.0", "id": id, "result": result}));
}

fn validate_hybrid_initialize(shared: &Shared, params: &Value) {
    if params.get("protocolVersion") != Some(&json!(2)) {
        shared.violation("hybrid initialize version missing");
    }
    let info = params.get("info");
    match info {
        Some(value) if value.is_object() => {}
        _ => shared.violation("v2 info shape missing"),
    }
    if let Some(info) = info {
        if info.get("name") != Some(&json!("acpc")) {
            shared.violation("implementation info mismatch");
        }
        if !info.get("version").is_some_and(Value::is_string) {
            shared.violation("implementation version missing");
        }
    }
    if !params.get("capabilities").is_some_and(Value::is_object) {
        shared.violation("v2 capabilities missing");
    }
    if params.get("clientInfo") != info {
        shared.violation("legacy client info mismatch");
    }
    if !params
        .get("clientCapabilities")
        .is_some_and(Value::is_object)
    {
        shared.violation("legacy client capabilities missing");
    }
}

fn initialize_result(scenario: &Scenario) -> Value {
    let info = json!({"name": scenario.agent_name, "version": "0"});
    match scenario.version {
        FakeVersion::V2 => {
            let mut session = json!({});
            if scenario.capabilities.system_prompt {
                session["systemPrompt"] = json!({});
            }
            if scenario.capabilities.mcp_http {
                session["mcp"] = json!({"http": true});
            } else if scenario.capabilities.mcp_stdio {
                session["mcp"] = json!({"stdio": true});
            }
            json!({
                "protocolVersion": 2,
                "info": info,
                "capabilities": {"session": session},
            })
        }
        FakeVersion::V1 => {
            let mut session_capabilities = json!({});
            if scenario.capabilities.list {
                session_capabilities["list"] = json!({});
            }
            if scenario.capabilities.system_prompt {
                session_capabilities["systemPrompt"] = json!({});
            }
            let mut capabilities = json!({
                "sessionCapabilities": session_capabilities,
                "mcpCapabilities": {"stdio": false, "http": false},
            });
            if scenario.capabilities.mcp_capabilities_null {
                capabilities["mcpCapabilities"] = Value::Null;
            } else if scenario.capabilities.mcp_http {
                capabilities["mcpCapabilities"] = json!({"http": true, "stdio": false});
            } else if scenario.capabilities.mcp_stdio {
                capabilities["mcpCapabilities"] = json!({"stdio": true, "http": false});
            }
            if scenario.capabilities.load {
                capabilities["loadSession"] = json!(true);
            }
            json!({
                "protocolVersion": 1,
                "agentInfo": info,
                "agentCapabilities": capabilities,
            })
        }
    }
}

async fn handle_session_new(shared: &Arc<Shared>, id: Option<Value>, params: Value) {
    let marker = shared.scenario.forbid_new_when_file.as_deref();
    let marker_hit = marker.is_some_and(|path| std::path::Path::new(path).exists());
    if shared.scenario.forbid_session_new || marker_hit {
        shared.violation("session/new was called during native attach");
    }
    if shared.initialize_count.load(Ordering::SeqCst) != 1 {
        shared.violation("session/new arrived before initialize");
    }
    if shared.scenario.validate_cwd_absolute {
        let cwd = params.get("cwd").and_then(Value::as_str);
        if !cwd.is_some_and(|value| std::path::Path::new(value).is_absolute()) {
            shared.violation("session/new cwd was not absolute");
        }
    }
    let servers = params.get("mcpServers").cloned();
    if shared.scenario.expect_plain_mcp_boundary {
        let valid = match shared.scenario.version {
            FakeVersion::V1 => servers == Some(Value::Array(Vec::new())),
            FakeVersion::V2 => servers.is_none(),
        };
        if !valid {
            shared.violation(format!(
                "plain session MCP server boundary mismatch: {servers:?}"
            ));
        }
    }
    if let Some(Value::Array(configs)) = servers.clone() {
        *shared
            .mcp_servers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = configs;
    }
    for line in &shared.scenario.session_new_stderr {
        eprintln!("{line}");
    }
    let Some(id) = id else { return };
    if let Some(error) = shared.scenario.session_new_error.clone() {
        let mut frame = json!({"code": error.code, "message": error.message});
        if let Some(data) = error.data {
            frame["data"] = data;
        }
        shared.send(json!({"jsonrpc": "2.0", "id": id, "error": frame}));
        return;
    }
    let session_id = shared.scenario.session_id.clone();
    *shared
        .active_session
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(session_id.clone());
    shared.send(json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": {"sessionId": session_id},
    }));
    if shared.scenario.version == FakeVersion::V2 {
        shared.notify(
            &session_id,
            json!({"sessionUpdate": "state_update", "state": "idle"}),
        );
    }
}

async fn handle_session_list(shared: &Arc<Shared>, id: Option<Value>, params: Value) {
    if shared.scenario.list_pages.is_empty() {
        shared.violation("session/list reached an unsupported fixture");
    }
    if shared.scenario.validate_cwd_absolute {
        let cwd = params.get("cwd").and_then(Value::as_str);
        if !cwd.is_some_and(|value| std::path::Path::new(value).is_absolute()) {
            shared.violation("session/list cwd was not absolute");
        }
    }
    let page_index = shared.list_pages_seen.fetch_add(1, Ordering::SeqCst);
    let pages = shared.scenario.list_pages.clone();
    let Some(page) = pages.get(page_index) else {
        shared.violation("session/list pagination did not terminate");
        if let Some(id) = id {
            shared.send(json!({"jsonrpc": "2.0", "id": id, "result": {"sessions": []}}));
        }
        return;
    };
    match page.expect_cursor.as_deref() {
        None => {
            if params.get("cursor").is_some() {
                shared.violation("first session/list page included a cursor");
            }
        }
        Some(expected) => {
            if params.get("cursor").and_then(Value::as_str) != Some(expected) {
                shared.violation("session/list cursor mismatch");
            }
        }
    }
    let cwd = params
        .get("cwd")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let sessions: Vec<Value> = page
        .sessions
        .iter()
        .map(|session| {
            let context = StepContext {
                prompt_text: String::new(),
                task: String::new(),
                session_id: session.session_id.clone(),
                cwd: cwd.clone(),
            };
            let mut row = json!({"sessionId": session.session_id});
            row["cwd"] = json!(
                session
                    .cwd
                    .as_deref()
                    .map(|value| expand(value, &context))
                    .unwrap_or_else(|| cwd.clone())
            );
            if let Some(title) = session.title.as_deref() {
                row["title"] = json!(expand(title, &context));
            }
            row
        })
        .collect();
    let mut result = json!({"sessions": sessions});
    if let Some(cursor) = page.next_cursor.as_deref() {
        result["nextCursor"] = json!(cursor);
    }
    if let Some(id) = id {
        shared.send(json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }
}

fn handle_attach(shared: &Arc<Shared>, id: Option<Value>, params: Value, method: &str) {
    let Some(script) = shared.scenario.attach.clone() else {
        shared.violation("native attach reached a normal fixture");
        return;
    };
    if shared.attach_seen.fetch_add(1, Ordering::SeqCst) != 0 {
        shared.violation("native attach was sent more than once");
    }
    let expected_method = match shared.scenario.version {
        FakeVersion::V1 => "session/load",
        FakeVersion::V2 => "session/resume",
    };
    if method != expected_method {
        shared.violation(format!(
            "{} did not use {}",
            shared.scenario.version.number(),
            expected_method
        ));
    }
    if let Some(required) = script.require_file.as_deref()
        && !std::path::Path::new(required).exists()
    {
        shared.violation("logical resume marker was missing");
    }
    if let Some(expected) = script.expect_session_id.as_deref()
        && params.get("sessionId").and_then(Value::as_str) != Some(expected)
    {
        shared.violation("wrong native attach session id");
    }
    if shared.scenario.validate_cwd_absolute {
        let cwd = params.get("cwd").and_then(Value::as_str);
        if !cwd.is_some_and(|value| std::path::Path::new(value).is_absolute()) {
            shared.violation("native attach cwd was not absolute");
        }
    }
    if script.forbid_replay_from && params.get("replayFrom").is_some() {
        shared.violation("attach included replayFrom");
    }
    if let Some(expected) = script.expect_replay_from.as_ref()
        && params.get("replayFrom") != Some(expected)
    {
        shared.violation("replayFrom mismatch");
    }
    let servers = params.get("mcpServers").cloned();
    if shared.scenario.expect_plain_mcp_boundary {
        let valid = match shared.scenario.version {
            FakeVersion::V1 => servers == Some(Value::Array(Vec::new())),
            FakeVersion::V2 => servers.is_none(),
        };
        if !valid {
            shared.violation(format!(
                "plain native attach MCP server boundary mismatch: {servers:?}"
            ));
        }
    }
    if let Some(session) = params.get("sessionId").and_then(Value::as_str) {
        *shared
            .active_session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(session.to_owned());
    }
    let session = params
        .get("sessionId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let context = StepContext {
        prompt_text: String::new(),
        task: String::new(),
        session_id: session.clone(),
        cwd: params
            .get("cwd")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
    };
    tokio::spawn(run_steps(
        Arc::clone(shared),
        script.steps,
        context,
        AttachOutcome::Respond(id),
        0,
    ));
}

fn handle_cancel(shared: &Arc<Shared>, id: Option<Value>, params: &Value) {
    if shared.scenario.cancel.validate_notification && id.is_some() {
        shared.violation("session/cancel was a request rather than a notification");
    }
    let count = shared.cancel_count.fetch_add(1, Ordering::SeqCst) + 1;
    if let Some(path) = shared.scenario.cancel.count_file.as_deref() {
        let _ = std::fs::write(path, count.to_string());
    }
    if shared.scenario.cancel.expect_prompt_count > 0 {
        let prompts = shared.prompt_count.load(Ordering::SeqCst);
        if prompts != shared.scenario.cancel.expect_prompt_count {
            shared.violation("session/cancel arrived outside the first turn");
        }
    }
    if shared.scenario.cancel.validate_session_params {
        let active = shared
            .active_session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        if let Some(active) = active {
            let expected = json!({"sessionId": active});
            if *params != expected {
                shared.violation(format!("session/cancel params mismatch: {params}"));
            }
        }
    }
    let _ = shared.cancel_watch.send_replace(count as u64);
}

enum AttachOutcome {
    Respond(Option<Value>),
    Prompt {
        request_id: Option<Value>,
        version: FakeVersion,
    },
}

fn handle_prompt(shared: &Arc<Shared>, id: Option<Value>, params: Value) {
    if shared.scenario.validate_turn_serial && shared.in_flight.fetch_add(1, Ordering::SeqCst) > 0 {
        shared.violation("subsequent prompt arrived before the prior turn finished");
    }
    let count = shared.prompt_count.fetch_add(1, Ordering::SeqCst) + 1;
    if let Some(path) = shared.scenario.prompt_count_file.as_deref() {
        let _ = std::fs::write(path, count.to_string());
    }
    if shared.scenario.prompt_at_most_once && count > 1 {
        shared.violation("prompt was sent more than once");
    }
    let prompt_text = params
        .get("prompt")
        .and_then(Value::as_array)
        .map(|parts| {
            parts
                .iter()
                .filter_map(|part| part.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_default();
    if shared.scenario.validate_prompt_shape {
        let shape_valid = params
            .get("prompt")
            .and_then(Value::as_array)
            .is_some_and(|parts| {
                parts.iter().all(|part| {
                    part.get("type").and_then(Value::as_str) == Some("text")
                        && part.get("text").is_some_and(Value::is_string)
                })
            });
        if !shape_valid {
            shared.violation("prompt shape mismatch");
        }
    }
    let session = params
        .get("sessionId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let scripts = shared.scenario.prompts.clone();
    let script = scripts.get(count - 1).cloned().or_else(|| {
        if shared.scenario.repeat_last_prompt {
            scripts.last().cloned()
        } else {
            None
        }
    });
    let Some(script) = script else {
        shared.violation(format!("unexpected prompt {count}"));
        if let Some(id) = id {
            shared.send(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {"stopReason": "end_turn"},
            }));
        }
        return;
    };
    if let Some(expected) = script.expect_text.as_deref()
        && prompt_text != expected
    {
        shared.violation(format!(
            "prompt text mismatch: {prompt_text:?} != {expected:?}"
        ));
    }
    if let Some(active) = shared
        .active_session
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
        && !session.is_empty()
        && session != active
    {
        shared.violation("wrong session id");
    }
    let cancel_baseline = *shared.cancel_watch.borrow();
    let version = shared.scenario.version;
    let ack = script.ack.unwrap_or(version == FakeVersion::V2);
    if ack && version == FakeVersion::V2 {
        shared.notify(
            &session,
            json!({"sessionUpdate": "state_update", "state": "running"}),
        );
        if let Some(id) = id.clone() {
            shared.send(json!({"jsonrpc": "2.0", "id": id, "result": {}}));
        }
    }
    let cwd = std::env::current_dir()
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    let context = StepContext {
        task: extract_task(&prompt_text),
        prompt_text,
        session_id: session,
        cwd,
    };
    let serial_shared = Arc::clone(shared);
    let serial = shared.scenario.validate_turn_serial;
    tokio::spawn(async move {
        run_steps(
            Arc::clone(&serial_shared),
            script.steps,
            context,
            AttachOutcome::Prompt {
                request_id: id,
                version,
            },
            cancel_baseline,
        )
        .await;
        if serial {
            serial_shared.in_flight.fetch_sub(1, Ordering::SeqCst);
        }
    });
}

async fn run_steps(
    shared: Arc<Shared>,
    steps: Vec<Step>,
    context: StepContext,
    outcome: AttachOutcome,
    cancel_baseline: u64,
) {
    for step in steps {
        if matches!(step, Step::Finish { .. }) {
            finish_turn(&shared, &outcome, &context, &step);
        } else {
            crate::fake_acp_steps::run_step(&shared, step, &context, cancel_baseline).await;
        }
    }
}

fn finish_turn(shared: &Shared, outcome: &AttachOutcome, context: &StepContext, step: &Step) {
    let stop_reason = match step {
        Step::Finish { stop_reason } => stop_reason.clone().unwrap_or_else(|| "end_turn".into()),
        _ => "end_turn".into(),
    };
    match outcome {
        AttachOutcome::Respond(id) => {
            if let Some(id) = id {
                shared.send(json!({"jsonrpc": "2.0", "id": id, "result": {}}));
            }
        }
        AttachOutcome::Prompt {
            request_id,
            version,
        } => match version {
            FakeVersion::V1 => {
                if let Some(id) = request_id {
                    shared.send(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {"stopReason": stop_reason},
                    }));
                }
            }
            FakeVersion::V2 => {
                shared.notify(
                    &context.session_id,
                    json!({"sessionUpdate": "state_update", "state": "idle", "stopReason": stop_reason}),
                );
            }
        },
    }
}
