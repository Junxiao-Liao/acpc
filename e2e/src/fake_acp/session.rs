use std::sync::Arc;
use std::sync::atomic::Ordering;

use serde_json::{Value, json};
use tokio::io::AsyncReadExt;

use crate::fake_acp_controls::{
    handle_set_config_option, handle_set_mode, handle_set_model, session_result_fields,
};
use crate::fake_acp_runtime::{Shared, StepContext, expand, id_key};
use crate::fake_acp_spec::{FakeVersion, Scenario};
use crate::fake_acp_steps::write_stderr_line;
use crate::fake_acp_turns::{AttachOutcome, handle_cancel, handle_prompt, handle_steer, run_steps};

pub(crate) async fn dispatch(shared: &Arc<Shared>, message: Value) {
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
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .remove(&key);
            if let Some(sender) = sender {
                let _ = sender.send(message);
            } else if shared.scenario.reject_unmatched_responses {
                shared.violation(format!("unexpected or duplicate RPC response {key:?}"));
            }
        }
        return;
    }
    let method = method.unwrap_or_default();
    match method.as_str() {
        "initialize" => handle_initialize(shared, id, &params).await,
        "session/new" => handle_session_new(shared, id, &params).await,
        "session/list" => handle_session_list(shared, id, &params).await,
        "session/load" | "session/resume" => handle_attach(shared, id, &params, &method),
        "session/prompt" => handle_prompt(shared, id, &params),
        "session/cancel" => handle_cancel(shared, id.as_ref(), &params),
        "session/steer" => handle_steer(shared, id, &params),
        "session/set_model" => handle_set_model(shared, id, &params),
        "session/set_config_option" => {
            hold_mode_change(shared, &params).await;
            handle_set_config_option(shared, id, &params);
        }
        "session/set_mode" => handle_set_mode(shared, id, &params),
        _ => {}
    }
}

async fn hold_mode_change(shared: &Shared, params: &Value) {
    let changes_mode = params.get("configId").and_then(Value::as_str) == Some("mode");
    let release = shared.scenario.controls.mode_change_waits_for.as_ref();
    if let Some(release) = release.filter(|_| changes_mode) {
        while !std::path::Path::new(release).exists() {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    }
}

async fn handle_initialize(shared: &Arc<Shared>, id: Option<Value>, params: &Value) {
    let count = shared.initialize_count.fetch_add(1, Ordering::SeqCst) + 1;
    if count != 1 {
        shared.violation("initialize was sent more than once");
    }
    if shared.scenario.validate_initialize_hybrid {
        validate_hybrid_initialize(shared, params);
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
    let mut result = match scenario.version {
        FakeVersion::V2 => {
            let mut session = json!({});
            if scenario.capabilities.system_prompt {
                session["systemPrompt"] = json!({});
            }
            if scenario.capabilities.additional_directories {
                session["additionalDirectories"] = json!({});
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
            if scenario.capabilities.additional_directories {
                session_capabilities["additionalDirectories"] = json!({});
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
    };
    let mut meta = json!({});
    if scenario.capabilities.mid_turn_steer {
        meta["acpc/midTurnInput"] = json!(true);
    }
    if scenario.capabilities.mid_turn_prompts {
        meta["cognition.ai/midTurnPrompts"] = json!(true);
    }
    if !scenario.capabilities.no_native_delegation_switch {
        meta["acpc/nativeDelegation"] = json!(true);
    }
    if meta.as_object().is_some_and(|meta| !meta.is_empty()) {
        result["_meta"] = meta;
    }
    result
}

fn sanitized_mcp_server(config: &Value) -> Value {
    let headers = config
        .get("headers")
        .and_then(Value::as_array)
        .map_or_default(|items| {
            items
                .iter()
                .filter_map(|item| item.get("name").cloned())
                .collect::<Vec<_>>()
        });
    let env = config
        .get("env")
        .and_then(Value::as_array)
        .map_or_default(|items| {
            items
                .iter()
                .filter_map(|item| item.get("name").cloned())
                .collect::<Vec<_>>()
        });
    json!({
        "name": config.get("name").cloned().unwrap_or(Value::Null),
        "type": config.get("type").cloned().unwrap_or(Value::Null),
        "has_url": config.get("url").is_some_and(Value::is_string),
        "header_names": headers,
        "command_absolute": config.get("command").and_then(Value::as_str).is_some_and(|command| std::path::Path::new(command).is_absolute()),
        "args": config.get("args").cloned().unwrap_or(Value::Null),
        "env_names": env,
    })
}

fn session_params_record(params: &Value) -> Value {
    let servers = params
        .get("mcpServers")
        .and_then(Value::as_array)
        .map_or_default(|items| items.iter().map(sanitized_mcp_server).collect::<Vec<_>>());
    let system_text = params
        .get("systemPrompt")
        .and_then(|prompt| prompt.get("content"))
        .and_then(Value::as_array)
        .map_or_default(|parts| {
            parts
                .iter()
                .filter_map(|part| part.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("")
        });
    json!({
        "cwd": params.get("cwd").cloned().unwrap_or(Value::Null),
        "mcp_servers": servers,
        "mcp_servers_present": params.get("mcpServers").is_some(),
        "system_text": system_text,
        "has_system_prompt": params.get("systemPrompt").is_some(),
        "system_prompt_mode": params.get("systemPrompt").and_then(|prompt| prompt.get("mode")),
        "additional_directories": params.get("additionalDirectories"),
        "meta": params.get("_meta"),
    })
}

async fn handle_session_new(shared: &Arc<Shared>, id: Option<Value>, params: &Value) {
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
    keep_mcp_servers(shared, servers.as_ref());
    if shared.scenario.record_session_params {
        shared.record("session_new", &session_params_record(params));
    }
    for line in &shared.scenario.session_new_stderr {
        write_stderr_line(line);
    }
    let Some(id) = id else { return };
    if let Some(address) = shared.scenario.session_new_gate {
        let released = address.ip().is_loopback()
            && tokio::time::timeout(crate::waiting::LONGER_THAN_A_TEST_WAITS, async {
                let mut gate = tokio::net::TcpStream::connect(address).await?;
                gate.read_u8().await
            })
            .await
            .is_ok_and(|value| value.is_ok_and(|byte| byte == 1));
        if !released {
            shared.violation("session/new fixture gate was not released");
            shared.send(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32603,"message":"fixture gate failed"}}));
            return;
        }
    }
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
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(session_id.clone());
    let mut result = session_result_fields(shared);
    result["sessionId"] = json!(session_id);
    shared.send(json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    }));
    if shared.scenario.version == FakeVersion::V2 && shared.scenario.emit_session_new_idle {
        shared.notify(
            &session_id,
            &json!({"sessionUpdate": "state_update", "state": "idle"}),
        );
    }
    if let Some(delay) = shared.scenario.controls.announce_commands_after_ms {
        tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
        let commands = &shared.scenario.controls.available_commands;
        shared.notify(
            &session_id,
            &json!({"sessionUpdate": "available_commands_update", "availableCommands": commands}),
        );
    }
}

async fn handle_session_list(shared: &Arc<Shared>, id: Option<Value>, params: &Value) {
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
                model: crate::fake_acp_runtime::current_model(shared),
            };
            let mut row = json!({"sessionId": session.session_id});
            row["cwd"] = json!(
                session
                    .cwd
                    .as_deref()
                    .map_or_else(|| cwd.clone(), |value| expand(value, &context))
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

fn handle_attach(shared: &Arc<Shared>, id: Option<Value>, params: &Value, method: &str) {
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
    if shared.scenario.record_session_params {
        let mut record = session_params_record(params);
        record["method"] = json!(method);
        record["session_id"] = params["sessionId"].clone();
        shared.record("session_attach", &record);
    }
    let servers = params.get("mcpServers").cloned();
    keep_mcp_servers(shared, servers.as_ref());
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
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(session.to_owned());
    }
    let session = params
        .get("sessionId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let context = StepContext {
        prompt_text: String::new(),
        task: String::new(),
        session_id: session,
        cwd: params
            .get("cwd")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
        model: crate::fake_acp_runtime::current_model(shared),
    };
    tokio::spawn(run_steps(
        Arc::clone(shared),
        script.steps,
        context,
        AttachOutcome::Respond(id),
        0,
    ));
}

fn keep_mcp_servers(shared: &Shared, servers: Option<&Value>) {
    if let Some(Value::Array(configs)) = servers {
        shared
            .mcp_servers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone_from(configs);
    }
}
