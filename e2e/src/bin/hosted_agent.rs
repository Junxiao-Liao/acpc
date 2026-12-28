#![expect(
    clippy::exit,
    reason = "the fixture stands in for a hosted harness, and the exit code is how it reports a failed isolation check or a scripted crash"
)]

use acpc_e2e::hosted_support::agent_sign_in;
use acpc_e2e::hosted_support::agent_turns::{BREAK_IN_THE_MIDDLE, Turn, notify, write};
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

struct HostedAgent<Input> {
    input: Input,
    fixture: PathBuf,
    target: String,
    model: String,
    message_id: String,
}

fn main() {
    let argv: Vec<_> = std::env::args().skip(1).collect();
    if argv.iter().any(|arg| arg == "--require-isolation") {
        require_isolation();
    }
    if argv.iter().any(|arg| arg == "--out-of-memory") {
        run_out_of_memory();
    }
    if let Some(address) = argv
        .iter()
        .position(|arg| arg == "--sign-in")
        .and_then(|place| argv.get(place + 1))
    {
        run_sign_in(address);
    }
    let fixture = std::env::var_os("ACPC_HOSTED_AGENT_FIXTURE")
        .map(PathBuf::from)
        .or_else(|| {
            argv.iter()
                .find(|arg| arg.as_str() != "--require-isolation")
                .map(PathBuf::from)
        })
        .unwrap_or_else(|| PathBuf::from("."));
    let target = std::env::var("MOCK_IMAGE")
        .unwrap_or_else(|_| "unknown".to_owned())
        .chars()
        .take(12)
        .collect::<String>();
    HostedAgent {
        input: std::io::BufReader::new(std::io::stdin().lock()),
        fixture,
        target,
        model: "alpha-fast".to_owned(),
        message_id: "mock-answer".to_owned(),
    }
    .serve();
}

impl<Input: BufRead> HostedAgent<Input> {
    fn serve(&mut self) {
        let mut line = String::new();
        loop {
            line.clear();
            let Ok(read) = self.input.read_line(&mut line) else {
                return;
            };
            if read == 0 {
                return;
            }
            let Ok(message) = serde_json::from_str::<Value>(&line) else {
                std::process::exit(1);
            };
            self.dispatch(&message);
        }
    }

    fn dispatch(&mut self, message: &Value) {
        let method = message.get("method").and_then(Value::as_str).unwrap_or("");
        let request_id = message.get("id").unwrap_or(&Value::Null);
        let params = message.get("params").unwrap_or(&Value::Null);
        match method {
            "initialize" => write(&json!({
                "jsonrpc":"2.0",
                "id":request_id,
                "result":{
                    "protocolVersion":2,
                    "info":{"name":"mock-hosted","version":"1"},
                    "capabilities":{
                        "session":{"systemPrompt":true},
                        "_meta":self.announced(),
                    }
                }
            })),
            "session/new" => self.start_session(request_id),
            "session/set_model" => {
                if let Some(selected) = params.get("modelId").and_then(Value::as_str) {
                    self.delay_change_when_asked_to(selected);
                    selected.clone_into(&mut self.model);
                }
                write(&json!({"jsonrpc":"2.0","id":request_id,"result":{}}));
            }
            "session/set_config_option" => self.set_config_option(request_id, params),
            "session/prompt" => self.handle_prompt(request_id, params),
            _ => {}
        }
    }

    fn announced(&self) -> Value {
        std::fs::read(self.fixture.join("announced.json"))
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_else(|| json!({}))
    }

    fn start_session(&self, request_id: &Value) {
        append_text(
            &self.fixture.join("launches.txt"),
            &format!("{}\n", self.target),
        );
        write(&json!({
            "jsonrpc":"2.0",
            "id":request_id,
            "result":{
                "sessionId":"mock-session",
                "models":{
                    "currentModelId":self.model,
                    "availableModels":[
                        {"modelId":"beta-deep","name":"Beta"},
                        {"modelId":"alpha-fast","name":"Alpha"},
                        {"modelId":"tiny","name":"Tiny"}
                    ]
                },
                "configOptions":[{
                    "id":"thought_level",
                    "name":"Effort",
                    "category":"thought_level",
                    "type":"select",
                    "currentValue":"medium",
                    "options":effort_options()
                }]
            }
        }));
    }

    fn delay_change_when_asked_to(&self, chosen: &str) {
        let slow_changes = self.fixture.join("slow-changes.txt");
        if slow_changes.exists() {
            append_text(&slow_changes, &format!("{chosen}\n"));
            std::thread::sleep(Duration::from_millis(700));
        }
    }

    fn set_config_option(&mut self, request_id: &Value, params: &Value) {
        let config_id = params.get("configId").and_then(Value::as_str).unwrap_or("");
        let value = params.get("value").cloned().unwrap_or(Value::Null);
        append_json(
            &self.fixture.join("prompts.jsonl"),
            &json!({"config_write":{"id":config_id,"value":value}}),
        );
        self.delay_change_when_asked_to(value.as_str().unwrap_or(""));
        if config_id == "thought_level" {
            let current_value = params
                .get("value")
                .cloned()
                .unwrap_or_else(|| json!("medium"));
            write(&json!({
                "jsonrpc":"2.0",
                "id":request_id,
                "result":{
                    "configOptions":[{
                        "id":"thought_level",
                        "category":"thought_level",
                        "type":"select",
                        "currentValue":current_value,
                        "options":effort_options()
                    }]
                }
            }));
        } else {
            if let Some(selected) = value.as_str() {
                selected.clone_into(&mut self.model);
            }
            write(&json!({
                "jsonrpc":"2.0",
                "id":request_id,
                "result":{"configOptions":[{"id":"model","currentValue":self.model}]}
            }));
        }
    }

    fn handle_prompt(&mut self, request_id: &Value, params: &Value) {
        let session = params.get("sessionId").unwrap_or(&Value::Null);
        let text = params
            .get("prompt")
            .and_then(Value::as_array)
            .and_then(|parts| parts.first())
            .and_then(|part| part.get("text"))
            .and_then(Value::as_str)
            .unwrap_or("");
        write(&json!({"jsonrpc":"2.0","id":request_id,"result":{}}));
        notify(
            session,
            &json!({"sessionUpdate":"state_update","state":"running"}),
        );
        let payload = prompt_payload(text);
        append_json(&self.fixture.join("prompts.jsonl"), &payload);
        let turn = Turn {
            session,
            message: payload.get("message").and_then(Value::as_str).unwrap_or(""),
            fixture: &self.fixture,
        };
        if let Some(stop_reason) = turn.play(&mut self.input) {
            notify(
                session,
                &json!({"sessionUpdate":"state_update","state":"idle","stopReason":stop_reason}),
            );
            return;
        }
        let answer = self.answer(session, &payload);
        notify(
            session,
            &json!({
                "sessionUpdate":"agent_message_chunk",
                "messageId":self.message_id,
                "content":{"type":"text","text":answer}
            }),
        );
        notify(
            session,
            &json!({"sessionUpdate":"state_update","state":"idle","stopReason":"end_turn"}),
        );
    }

    fn answer(&mut self, session: &Value, payload: &Value) -> String {
        let message = payload.get("message").and_then(Value::as_str).unwrap_or("");
        if let Some(request) = message.strip_prefix("web request ") {
            return web_request(request);
        }
        match message {
            "show environment" => shown_environment(),
            "show sign-in" => agent_sign_in::saved().unwrap_or_default().to_string(),
            "renew sign-in" => finished(agent_sign_in::renew()),
            "fail now" | "cloud failing test" | BREAK_IN_THE_MIDDLE => std::process::exit(9),
            "cloud held test" => answer_after_release().to_owned(),
            "cloud first test" => answer_first_turn(payload).to_owned(),
            "cloud follow-up test" => answer_follow_up_turn(payload).to_owned(),
            "cloud retry test" => answer_retry_turn(payload).to_owned(),
            "oversized input" => "oversized".to_owned(),
            "form please" => self.answer_form(session).to_owned(),
            "permission please" => self.answer_permission(session).to_owned(),
            "slow answer" => {
                std::thread::sleep(Duration::from_millis(1200));
                "slow complete".to_owned()
            }
            "slow save" => answer_with_large_tool_calls(session).to_owned(),
            "fragmented answer" => self.answer_in_fragments(session).to_owned(),
            _ => self.answer_with_context(session, payload, message),
        }
    }

    fn answer_form(&mut self, session: &Value) -> &'static str {
        write(&json!({
            "jsonrpc":"2.0",
            "id":"mock-form",
            "method":"elicitation/create",
            "params":{
                "sessionId":session,
                "mode":"form",
                "message":"Pick a value",
                "requestedSchema":{
                    "type":"object",
                    "properties":{
                        "choice":{
                            "type":"string",
                            "oneOf":[{"const":"one","title":"One"}]
                        }
                    },
                    "required":["choice"]
                }
            }
        }));
        let response = read_response(&mut self.input);
        if response
            .get("result")
            .and_then(|result| result.get("action"))
            .and_then(Value::as_str)
            == Some("accept")
        {
            "form accepted"
        } else {
            "form unresolved"
        }
    }

    fn answer_permission(&mut self, session: &Value) -> &'static str {
        write(&json!({
            "jsonrpc":"2.0",
            "id":"mock-permission",
            "method":"session/request_permission",
            "params":{
                "sessionId":session,
                "toolCall":{"toolCallId":"mock-tool","title":"Use mock tool","kind":"execute","rawInput":{}},
                "options":[
                    {"optionId":"allow","name":"Allow","kind":"allow_once"},
                    {"optionId":"deny","name":"Deny","kind":"reject_once"}
                ]
            }
        }));
        let response = read_response(&mut self.input);
        if response
            .get("result")
            .and_then(|result| result.get("outcome"))
            .and_then(|outcome| outcome.get("optionId"))
            .and_then(Value::as_str)
            == Some("allow")
        {
            "permission accepted"
        } else {
            "permission denied"
        }
    }

    fn answer_in_fragments(&mut self, session: &Value) -> &'static str {
        "fragmented".clone_into(&mut self.message_id);
        notify(
            session,
            &json!({
                "sessionUpdate":"agent_thought_chunk",
                "content":{"type":"text","text":"hidden thought"}
            }),
        );
        notify(
            session,
            &json!({
                "sessionUpdate":"tool_call",
                "toolCallId":"hidden-tool",
                "title":"hidden tool",
                "status":"completed"
            }),
        );
        notify(
            session,
            &json!({
                "sessionUpdate":"agent_message_chunk",
                "messageId":"fragmented",
                "content":{"type":"text","text":"part-one "}
            }),
        );
        std::thread::sleep(Duration::from_millis(200));
        notify(
            session,
            &json!({
                "sessionUpdate":"agent_message_chunk",
                "messageId":"fragmented",
                "content":{"type":"text","text":"part-two "}
            }),
        );
        "part-three"
    }

    fn answer_with_context(&self, session: &Value, payload: &Value, message: &str) -> String {
        let history_len = payload
            .get("history")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        if message == "tool heavy" {
            for index in 0..20 {
                notify(
                    session,
                    &json!({
                        "sessionUpdate":"tool_call",
                        "toolCallId":format!("tool-{index}"),
                        "title":"mock tool",
                        "status":"completed"
                    }),
                );
            }
        }
        format!(
            "answer:{}:{}:{message}:h{history_len}",
            self.target, self.model
        )
    }
}

fn shown_environment() -> String {
    std::env::vars()
        .map(|(name, value)| format!("{name}={value}\n"))
        .collect()
}

fn web_request(request: &str) -> String {
    let answer = async {
        let mut words = request.split_whitespace();
        let method = words.next().unwrap_or("GET").parse()?;
        let key = std::env::var("FIXTURE_KEY").unwrap_or_default();
        let mut outgoing =
            agent_sign_in::client()?.request(method, words.next().unwrap_or_default());
        for word in words {
            outgoing = match word {
                "with-key" => outgoing.bearer_auth(&key),
                "with-sign-in" => outgoing.bearer_auth(agent_sign_in::saved_token("access_token")),
                body => outgoing.body(body.to_owned()),
            };
        }
        let answer = outgoing.send().await?;
        anyhow::Ok(format!(
            "{} {}",
            answer.status().as_u16(),
            answer.text().await?
        ))
    };
    finished(answer)
}

fn run_sign_in(address: &str) -> ! {
    let mut input = std::io::stdin().lock();
    let show = |line: &str| {
        let mut output = std::io::stdout().lock();
        require(
            writeln!(output, "{line}")
                .and_then(|()| output.flush())
                .is_ok(),
        );
    };
    let outcome = wait_for(agent_sign_in::sign_in(address, &mut input, show));
    std::process::exit(i32::from(outcome.is_err()))
}

fn wait_for<T>(work: impl Future<Output = anyhow::Result<T>>) -> anyhow::Result<T> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(work)
}

fn finished(answer: impl Future<Output = anyhow::Result<String>>) -> String {
    wait_for(answer).unwrap_or_else(|error| format!("failed: {error:#}"))
}

fn effort_options() -> Value {
    json!([
        {"value":"low","name":"Low"},
        {"value":"medium","name":"Medium"},
        {"value":"high","name":"High"}
    ])
}

fn answer_after_release() -> &'static str {
    require(std::fs::File::create("/tmp/acpc-turn-ready").is_ok());
    let started = std::time::Instant::now();
    while !Path::new("/tmp/acpc-turn-release").exists() {
        require(started.elapsed() < Duration::from_secs(50));
        std::thread::sleep(Duration::from_millis(25));
    }
    "cloud held answer"
}

fn answer_first_turn(payload: &Value) -> &'static str {
    require(!Path::new("durable-marker").exists());
    require(std::fs::write("durable-marker", "chat-only").is_ok());
    require(
        payload.get("project_instructions").and_then(Value::as_str) == Some("Prefer plain text"),
    );
    require(
        payload
            .get("history")
            .and_then(Value::as_array)
            .is_some_and(Vec::is_empty),
    );
    "cloud first answer"
}

fn answer_follow_up_turn(payload: &Value) -> &'static str {
    require(std::fs::read_to_string("durable-marker").ok().as_deref() == Some("chat-only"));
    require(
        payload.get("history")
            == Some(&json!([
                {"role":"user","text":"cloud first test"},
                {"role":"assistant","text":"cloud first answer"}
            ])),
    );
    "cloud follow-up answer"
}

fn answer_retry_turn(payload: &Value) -> &'static str {
    require(
        payload.get("history")
            == Some(&json!([
                {"role":"user","text":"cloud held test"},
                {"role":"assistant","text":"cloud held answer"}
            ])),
    );
    "cloud retry answer"
}

fn answer_with_large_tool_calls(session: &Value) -> &'static str {
    for index in 0..60 {
        notify(
            session,
            &json!({
                "sessionUpdate":"tool_call",
                "toolCallId":format!("save-tool-{index}"),
                "title":format!("save tool {}", "x".repeat(16 * 1024)),
                "status":"completed"
            }),
        );
    }
    "slow save complete"
}

fn run_out_of_memory() -> ! {
    if let Some(marker) = std::env::var_os("MOCK_OUT_OF_MEMORY_MARKER") {
        require(std::fs::write(marker, "").is_ok());
    }
    std::process::exit(137)
}

#[track_caller]
fn require(condition: bool) {
    if !condition {
        acpc_e2e::failure_details::show(
            "not as required",
            &std::panic::Location::caller().to_string(),
        );
        std::process::exit(2);
    }
}

fn require_isolation() {
    require(std::env::var_os("ACPC_HOST_TEST_SENTINEL").is_none());
    require(std::env::current_dir().ok().as_deref() == Some(Path::new("/workspace")));
    require(std::fs::write("workspace-write-probe", "ok").is_ok());
    require(std::fs::write("/tmp/temp-write-probe", "ok").is_ok());
    require(
        std::net::UdpSocket::bind("0.0.0.0:0")
            .and_then(|socket| socket.connect("192.0.2.1:80"))
            .is_err(),
    );
    require_unprivileged_read_only_root();
}

#[cfg(unix)]
fn require_unprivileged_read_only_root() {
    require(!nix::unistd::getuid().is_root());
    let flags = nix::sys::statvfs::statvfs("/").map(|stat| stat.flags());
    require(flags.is_ok_and(|flags| flags.contains(nix::sys::statvfs::FsFlags::ST_RDONLY)));
}

#[cfg(not(unix))]
fn require_unprivileged_read_only_root() {}

fn append_text(path: &Path, text: &str) {
    let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    else {
        return;
    };
    let _ = file.write_all(text.as_bytes());
}

fn append_json(path: &Path, value: &Value) {
    let Ok(encoded) = serde_json::to_string(value) else {
        return;
    };
    append_text(path, &format!("{encoded}\n"));
}

fn prompt_payload(text: &str) -> Value {
    let last = text.lines().last().unwrap_or("");
    if text.starts_with("Summarize the quoted prior conversation") {
        let compaction = serde_json::from_str::<Value>(last).unwrap_or_else(|_| json!({}));
        return json!({
            "message":"summary",
            "prior_summary":compaction.get("prior_summary").cloned().unwrap_or(Value::Null)
        });
    }
    let research = [
        "Check these statements.",
        "Continue an earlier research run.",
    ];
    if research.iter().any(|start| text.starts_with(start)) {
        return json!({"message":text});
    }
    match serde_json::from_str::<Value>(last) {
        Ok(payload) if payload.is_object() => payload,
        Ok(_) | Err(_) => json!({"message":text}),
    }
}

fn read_response(input: &mut impl BufRead) -> Value {
    let mut line = String::new();
    match input.read_line(&mut line) {
        Ok(0) | Err(_) => std::process::exit(1),
        Ok(_) => serde_json::from_str(&line).unwrap_or_else(|_| std::process::exit(1)),
    }
}
