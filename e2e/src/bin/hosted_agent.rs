use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn main() {
    let argv: Vec<_> = std::env::args().skip(1).collect();
    if argv.iter().any(|arg| arg == "--require-isolation") {
        require_isolation();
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
    let mut model = "alpha-fast".to_owned();
    let mut message_id = "mock-answer".to_owned();
    let stdin = std::io::stdin();
    let mut input = std::io::BufReader::new(stdin.lock());
    let mut line = String::new();
    loop {
        line.clear();
        let read = match input.read_line(&mut line) {
            Ok(read) => read,
            Err(_) => return,
        };
        if read == 0 {
            return;
        }
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            std::process::exit(1);
        };
        let method = message.get("method").and_then(Value::as_str).unwrap_or("");
        let request_id = message.get("id").cloned().unwrap_or(Value::Null);
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        match method {
            "initialize" => write(&json!({
                "jsonrpc":"2.0",
                "id":request_id,
                "result":{
                    "protocolVersion":2,
                    "info":{"name":"mock-hosted","version":"1"},
                    "capabilities":{"session":{"systemPrompt":true}}
                }
            })),
            "session/new" => {
                append_text(&fixture.join("launches.txt"), &format!("{target}\n"));
                write(&json!({
                    "jsonrpc":"2.0",
                    "id":request_id,
                    "result":{
                        "sessionId":"mock-session",
                        "models":{
                            "currentModelId":model,
                            "availableModels":[
                                {"modelId":"alpha-fast","name":"Alpha"},
                                {"modelId":"beta-deep","name":"Beta"},
                                {"modelId":"tiny","name":"Tiny"}
                            ]
                        },
                        "configOptions":[{
                            "id":"thought_level",
                            "name":"Effort",
                            "category":"thought_level",
                            "type":"select",
                            "currentValue":"medium",
                            "options":[
                                {"value":"low","name":"Low"},
                                {"value":"medium","name":"Medium"},
                                {"value":"high","name":"High"}
                            ]
                        }]
                    }
                }));
            }
            "session/set_model" => {
                if let Some(selected) = params.get("modelId").and_then(Value::as_str) {
                    model = selected.to_owned();
                }
                write(&json!({"jsonrpc":"2.0","id":request_id,"result":{}}));
            }
            "session/set_config_option" => {
                let config_id = params.get("configId").and_then(Value::as_str).unwrap_or("");
                let value = params.get("value").cloned().unwrap_or(Value::Null);
                append_json(
                    &fixture.join("prompts.jsonl"),
                    &json!({"config_write":{"id":config_id,"value":value}}),
                );
                let current_value = params
                    .get("value")
                    .cloned()
                    .unwrap_or_else(|| json!("medium"));
                if config_id == "thought_level" {
                    write(&json!({
                        "jsonrpc":"2.0",
                        "id":request_id,
                        "result":{
                            "configOptions":[{
                                "id":"thought_level",
                                "category":"thought_level",
                                "type":"select",
                                "currentValue":current_value,
                                "options":[
                                    {"value":"low","name":"Low"},
                                    {"value":"medium","name":"Medium"},
                                    {"value":"high","name":"High"}
                                ]
                            }]
                        }
                    }));
                } else {
                    if let Some(selected) = value.as_str() {
                        model = selected.to_owned();
                    }
                    write(&json!({
                        "jsonrpc":"2.0",
                        "id":request_id,
                        "result":{"configOptions":[{"id":"model","currentValue":model}]}
                    }));
                }
            }
            "session/prompt" => handle_prompt(
                &mut input,
                &fixture,
                &target,
                &model,
                &mut message_id,
                request_id,
                &params,
            ),
            _ => {}
        }
    }
}

fn require(condition: bool) {
    if !condition {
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
    #[cfg(unix)]
    {
        require(!nix::unistd::getuid().is_root());
        let flags = nix::sys::statvfs::statvfs("/")
            .map(|stat| stat.flags())
            .unwrap_or_else(|_| std::process::exit(2));
        require(flags.contains(nix::sys::statvfs::FsFlags::ST_RDONLY));
    }
}

fn write(message: &Value) {
    let Ok(encoded) = serde_json::to_string(message) else {
        return;
    };
    let stdout = std::io::stdout();
    let mut output = stdout.lock();
    let _ = output.write_all(encoded.as_bytes());
    let _ = output.write_all(b"\n");
    let _ = output.flush();
}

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

fn notify(session: &Value, update: Value) {
    write(&json!({
        "jsonrpc":"2.0",
        "method":"session/update",
        "params":{"sessionId":session,"update":update}
    }));
}

fn handle_prompt(
    input: &mut impl BufRead,
    fixture: &Path,
    target: &str,
    model: &str,
    message_id: &mut String,
    request_id: Value,
    params: &Value,
) {
    let session = params.get("sessionId").cloned().unwrap_or(Value::Null);
    let text = params
        .get("prompt")
        .and_then(Value::as_array)
        .and_then(|parts| parts.first())
        .and_then(|part| part.get("text"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    write(&json!({"jsonrpc":"2.0","id":request_id,"result":{}}));
    notify(
        &session,
        json!({"sessionUpdate":"state_update","state":"running"}),
    );
    let payload = prompt_payload(&text);
    append_json(&fixture.join("prompts.jsonl"), &payload);
    let message = payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    if message == "fail now" || message == "cloud failing test" {
        std::process::exit(9);
    }
    let answer = if message == "cloud held test" {
        require(std::fs::File::create("/tmp/acpc-turn-ready").is_ok());
        let started = std::time::Instant::now();
        while !Path::new("/tmp/acpc-turn-release").exists() {
            require(started.elapsed() < Duration::from_secs(50));
            std::thread::sleep(Duration::from_millis(25));
        }
        "cloud held answer".to_owned()
    } else if message == "cloud first test" {
        require(!Path::new("durable-marker").exists());
        require(std::fs::write("durable-marker", "chat-only").is_ok());
        require(
            payload.get("project_instructions").and_then(Value::as_str)
                == Some("Prefer plain text"),
        );
        require(
            payload
                .get("history")
                .and_then(Value::as_array)
                .is_some_and(Vec::is_empty),
        );
        "cloud first answer".to_owned()
    } else if message == "cloud follow-up test" {
        require(
            std::fs::read_to_string("durable-marker").ok().as_deref() == Some("chat-only"),
        );
        require(
            payload.get("history")
                == Some(&json!([
                    {"role":"user","text":"cloud first test"},
                    {"role":"assistant","text":"cloud first answer"}
                ])),
        );
        "cloud follow-up answer".to_owned()
    } else if message == "cloud retry test" {
        require(
            payload.get("history")
                == Some(&json!([
                    {"role":"user","text":"cloud held test"},
                    {"role":"assistant","text":"cloud held answer"}
                ])),
        );
        "cloud retry answer".to_owned()
    } else if message == "oversized input" {
        "oversized".to_owned()
    } else if message == "form please" {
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
        let response = read_response(input);
        if response
            .get("result")
            .and_then(|result| result.get("action"))
            .and_then(Value::as_str)
            == Some("accept")
        {
            "form accepted".to_owned()
        } else {
            "form unresolved".to_owned()
        }
    } else if message == "permission please" {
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
        let response = read_response(input);
        if response
            .get("result")
            .and_then(|result| result.get("outcome"))
            .and_then(|outcome| outcome.get("optionId"))
            .and_then(Value::as_str)
            == Some("allow")
        {
            "permission accepted".to_owned()
        } else {
            "permission denied".to_owned()
        }
    } else if message == "slow answer" {
        std::thread::sleep(Duration::from_millis(1200));
        "slow complete".to_owned()
    } else if message == "slow save" {
        for index in 0..60 {
            notify(
                &session,
                json!({
                    "sessionUpdate":"tool_call",
                    "toolCallId":format!("save-tool-{index}"),
                    "title":format!("save tool {}", "x".repeat(16 * 1024)),
                    "status":"completed"
                }),
            );
        }
        "slow save complete".to_owned()
    } else if message == "fragmented answer" {
        *message_id = "fragmented".to_owned();
        notify(
            &session,
            json!({
                "sessionUpdate":"agent_thought_chunk",
                "content":{"type":"text","text":"hidden thought"}
            }),
        );
        notify(
            &session,
            json!({
                "sessionUpdate":"tool_call",
                "toolCallId":"hidden-tool",
                "title":"hidden tool",
                "status":"completed"
            }),
        );
        notify(
            &session,
            json!({
                "sessionUpdate":"agent_message_chunk",
                "messageId":"fragmented",
                "content":{"type":"text","text":"part-one "}
            }),
        );
        std::thread::sleep(Duration::from_millis(200));
        notify(
            &session,
            json!({
                "sessionUpdate":"agent_message_chunk",
                "messageId":"fragmented",
                "content":{"type":"text","text":"part-two "}
            }),
        );
        "part-three".to_owned()
    } else {
        let history_len = payload
            .get("history")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        let answer = format!("answer:{target}:{model}:{message}:h{history_len}");
        if message == "tool heavy" {
            for index in 0..20 {
                notify(
                    &session,
                    json!({
                        "sessionUpdate":"tool_call",
                        "toolCallId":format!("tool-{index}"),
                        "title":"mock tool",
                        "status":"completed"
                    }),
                );
            }
        }
        answer
    };
    notify(
        &session,
        json!({
            "sessionUpdate":"agent_message_chunk",
            "messageId":message_id.as_str(),
            "content":{"type":"text","text":answer}
        }),
    );
    notify(
        &session,
        json!({"sessionUpdate":"state_update","state":"idle","stopReason":"end_turn"}),
    );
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
    match serde_json::from_str::<Value>(last) {
        Ok(payload) if payload.is_object() => payload,
        Ok(_) => std::process::exit(1),
        Err(_) => json!({"message":text}),
    }
}

fn read_response(input: &mut impl BufRead) -> Value {
    let mut line = String::new();
    match input.read_line(&mut line) {
        Ok(0) | Err(_) => std::process::exit(1),
        Ok(_) => serde_json::from_str(&line).unwrap_or_else(|_| std::process::exit(1)),
    }
}
