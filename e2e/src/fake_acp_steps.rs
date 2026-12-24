use std::sync::Arc;

use serde_json::{Value, json};

use crate::fake_acp_runtime::{
    Shared, StepContext, expand_value_with_vars, expand_with_vars, extract_embedded_json,
    json_pointer,
};
use crate::fake_acp_spec::{
    ElicitStep, ExtractPromptStep, FakeVersion, McpCallStep, McpHttpProbeStep, McpRequestStep,
    PermissionStep, Step, standard_permission_options,
};
use crate::mcp_client;

pub(crate) async fn run_step(
    shared: &Arc<Shared>,
    step: Step,
    context: &StepContext,
    cancel_baseline: u64,
) {
    match step {
        Step::State { state, stop_reason } => {
            let mut update = json!({"sessionUpdate": "state_update", "state": state});
            if let Some(reason) = stop_reason {
                update["stopReason"] = json!(reason);
            }
            shared.notify(&context.session_id, update);
        }
        Step::Text { text } => {
            shared.notify(
                &context.session_id,
                json!({
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": expand_with_vars(shared, &text, context)},
                }),
            );
        }
        Step::Chunks { pieces, message_id } => {
            for piece in pieces {
                let mut update = json!({
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": expand_with_vars(shared, &piece, context)},
                });
                if let Some(message_id) = message_id.as_deref() {
                    update["messageId"] = json!(expand_with_vars(shared, message_id, context));
                }
                shared.notify(&context.session_id, update);
            }
        }
        Step::Snapshot {
            message_id,
            content,
        } => {
            shared.notify(
                &context.session_id,
                json!({
                    "sessionUpdate": "agent_message",
                    "messageId": expand_with_vars(shared, &message_id, context),
                    "content": expand_value_with_vars(shared, &Value::Array(content), context),
                }),
            );
        }
        Step::Usage { used, size, cost } => {
            let mut update = json!({"sessionUpdate": "usage_update", "used": used, "size": size});
            if let Some(cost) = cost {
                update["cost"] = json!({"amount": cost.amount, "currency": cost.currency});
            }
            shared.notify(&context.session_id, update);
        }
        Step::Update { update } => shared.notify(&context.session_id, update),
        Step::Notice {
            severity,
            title,
            description,
        } => {
            let mut update = json!({
                "sessionUpdate": "notice",
                "severity": severity,
                "title": expand_with_vars(shared, &title, context),
            });
            if let Some(description) = description {
                update["description"] = json!(expand_with_vars(shared, &description, context));
            }
            shared.notify(&context.session_id, update);
        }
        Step::Permission(spec) => run_permission(shared, spec, context).await,
        Step::Elicit(spec) => run_elicit(shared, spec, context).await,
        Step::McpCall(spec) => run_mcp_call(shared, spec, context).await,
        Step::McpRequest(spec) => run_mcp_request(shared, spec, context).await,
        Step::McpHttpProbe(spec) => run_mcp_http_probe(shared, spec).await,
        Step::WorkerCommand(spec) => {
            crate::fake_acp_steps_worker::run_worker_command(shared, spec, context).await
        }
        Step::ExtractPrompt(spec) => run_extract_prompt(shared, spec, context),
        Step::ExpectPromptContains { text } => {
            let expected = expand_with_vars(shared, &text, context);
            if !context.prompt_text.contains(&expected) {
                shared.violation(format!(
                    "prompt missing expected fragment {expected:?}: {:?}",
                    context.prompt_text
                ));
            }
        }
        Step::WriteFile { path, content } => {
            let _ = std::fs::write(
                expand_with_vars(shared, &path, context),
                expand_with_vars(shared, &content, context),
            );
        }
        Step::ExitIfFileMissing { path, code } => {
            let path = expand_with_vars(shared, &path, context);
            if !std::path::Path::new(&path).exists() {
                std::process::exit(code);
            }
        }
        Step::WaitFile { path, timeout_ms } => {
            let path = expand_with_vars(shared, &path, context);
            let timeout = timeout_ms.unwrap_or(15_000);
            let start = std::time::Instant::now();
            loop {
                if std::path::Path::new(&path).exists() {
                    break;
                }
                if start.elapsed().as_millis() > u128::from(timeout) {
                    shared.violation(format!("wait file never appeared: {path}"));
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(15)).await;
            }
        }
        Step::WaitCancel => {
            let mut receiver = shared.cancel_watch.subscribe();
            if *receiver.borrow() == cancel_baseline {
                let _ =
                    tokio::time::timeout(std::time::Duration::from_secs(30), receiver.changed())
                        .await;
            }
        }
        Step::WaitSteer { count } => {
            let target = count.unwrap_or(1) as u64;
            let mut receiver = shared.steer_watch.subscribe();
            let wait = async {
                while *receiver.borrow() < target {
                    if receiver.changed().await.is_err() {
                        return;
                    }
                }
            };
            if tokio::time::timeout(std::time::Duration::from_secs(30), wait)
                .await
                .is_err()
            {
                shared.violation(format!("session/steer count {target} was not reached"));
            }
        }
        Step::Stderr { text } => {
            eprintln!("{}", expand_with_vars(shared, &text, context));
        }
        Step::Delay { ms } => {
            tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
        }
        Step::Record { kind, data } => {
            shared.record(&kind, expand_value_with_vars(shared, &data, context));
        }
        Step::Exit { code } => {
            shared.request_exit(code);
        }
        Step::CloseStdout => {
            crate::fake_acp_runtime::close_stdout_now();
        }
        Step::Finish { .. } => {}
    }
}

fn permission_frame(shared: &Shared, spec: &PermissionStep, context: &StepContext) -> Value {
    let options = if spec.options.is_empty() {
        standard_permission_options()
    } else {
        spec.options.clone()
    };
    let option_values: Vec<Value> = options
        .iter()
        .map(|option| {
            json!({"optionId": option.option_id, "name": option.name, "kind": option.kind})
        })
        .collect();
    let command = spec
        .command
        .as_deref()
        .map(|command| expand_with_vars(shared, command, context))
        .unwrap_or_default();
    match shared.scenario.version {
        FakeVersion::V1 => {
            if spec.bare {
                return json!({
                    "sessionId": context.session_id,
                });
            }
            let tool_call = spec
                .tool_call
                .as_ref()
                .map(|value| expand_value_with_vars(shared, value, context))
                .unwrap_or_else(|| {
                    json!({
                        "toolCallId": format!("call-{}", spec.id),
                        "kind": "execute",
                        "title": expand_with_vars(shared, &spec.title, context),
                        "rawInput": {"command": command, "shell": "sh"},
                    })
                });
            json!({
                "sessionId": context.session_id,
                "toolCall": tool_call,
                "options": option_values,
            })
        }
        FakeVersion::V2 => {
            let subject = spec
                .subject
                .as_ref()
                .map(|value| expand_value_with_vars(shared, value, context))
                .unwrap_or_else(
                    || json!({"type": "command", "command": command, "cwd": context.cwd}),
                );
            json!({
                "sessionId": context.session_id,
                "title": expand_with_vars(shared, &spec.title, context),
                "subject": subject,
                "options": option_values,
            })
        }
    }
}

async fn run_permission(shared: &Arc<Shared>, spec: PermissionStep, context: &StepContext) {
    let params = permission_frame(shared, &spec, context);
    let receiver = shared.request(&spec.id, "session/request_permission", params);
    if spec.no_wait {
        return;
    }
    let response = match tokio::time::timeout(std::time::Duration::from_secs(30), receiver).await {
        Ok(Ok(response)) => response,
        _ => {
            shared.violation(format!("permission {} response missing", spec.id));
            return;
        }
    };
    if let Some(expected_code) = spec.expect_error_code {
        let code = response
            .get("error")
            .and_then(|error| error.get("code"))
            .and_then(Value::as_i64);
        if code != Some(expected_code) {
            shared.violation(format!("permission {} error mismatch: {response}", spec.id));
        }
        return;
    }
    if response.get("error").is_some() {
        shared.violation(format!("permission {} errored: {response}", spec.id));
        return;
    }
    let outcome = response
        .get("result")
        .and_then(|result| result.get("outcome"))
        .cloned()
        .unwrap_or_else(|| json!({}));
    if let Some(expected) = spec.expect_outcome.as_deref()
        && outcome.get("outcome").and_then(Value::as_str) != Some(expected)
    {
        shared.violation(format!(
            "permission {} outcome mismatch: {outcome}",
            spec.id
        ));
    }
    if let Some(expected) = spec.expect_option_id.as_deref()
        && outcome.get("optionId").and_then(Value::as_str) != Some(expected)
    {
        shared.violation(format!("permission {} option mismatch: {outcome}", spec.id));
    }
    if let Some(expected) = spec.expect_reason_contains.as_deref() {
        let reason = response
            .get("result")
            .and_then(|result| result.get("_meta"))
            .and_then(|meta| meta.get("reason"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !reason.contains(expected) {
            shared.violation(format!(
                "permission {} reason mismatch: {response}",
                spec.id
            ));
        }
    }
}

async fn run_elicit(shared: &Arc<Shared>, spec: ElicitStep, context: &StepContext) {
    let mut params = json!({
        "sessionId": context.session_id,
        "mode": spec.mode,
        "message": expand_with_vars(shared, &spec.message, context),
    });
    if let Some(schema) = spec.requested_schema.as_ref() {
        params["requestedSchema"] = expand_value_with_vars(shared, schema, context);
    }
    if let Some(url) = spec.url.as_deref() {
        params["url"] = serde_json::Value::String(expand_with_vars(shared, url, context));
    }
    if let Some(elicitation_id) = spec.elicitation_id.as_deref() {
        params["elicitationId"] =
            serde_json::Value::String(expand_with_vars(shared, elicitation_id, context));
    }
    let receiver = shared.request(&spec.id, "elicitation/create", params);
    let response = match tokio::time::timeout(std::time::Duration::from_secs(30), receiver).await {
        Ok(Ok(response)) => response,
        _ => {
            shared.violation(format!("elicitation {} response missing", spec.id));
            return;
        }
    };
    if let Some(expected_code) = spec.expect_error_code {
        let code = response
            .get("error")
            .and_then(|error| error.get("code"))
            .and_then(Value::as_i64);
        if code != Some(expected_code) {
            shared.violation(format!(
                "elicitation {} error mismatch: {response}",
                spec.id
            ));
        }
        return;
    }
    if response.get("error").is_some() {
        shared.violation(format!("elicitation {} errored: {response}", spec.id));
        return;
    }
    let result = response.get("result").cloned().unwrap_or_else(|| json!({}));
    if let Some(expected) = spec.expect_action.as_deref()
        && result.get("action").and_then(Value::as_str) != Some(expected)
    {
        shared.violation(format!("elicitation {} action mismatch: {result}", spec.id));
    }
    if let Some(expected) = spec.expect_content.as_ref()
        && result.get("content") != Some(expected)
    {
        shared.violation(format!(
            "elicitation {} content mismatch: {result}",
            spec.id
        ));
    }
}

fn mcp_server_config(shared: &Shared, index: usize, label: &str) -> Option<Value> {
    let configs = shared
        .mcp_servers
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    let config = configs.get(index).cloned();
    if config.is_none() {
        shared.violation(format!("mcp server {index} missing for {label}"));
    }
    config
}

pub(crate) fn store_var(shared: &Shared, name: &str, value: Value) {
    shared
        .vars
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(name.to_owned(), value);
}

pub(crate) fn extract_vars(
    shared: &Shared,
    source: &Value,
    extractions: &[crate::fake_acp_spec::VarExtraction],
    label: &str,
) {
    for extraction in extractions {
        let Some(value) = json_pointer(source, &extraction.pointer) else {
            shared.violation(format!(
                "mcp extraction {} missing for {label}",
                extraction.pointer
            ));
            continue;
        };
        store_var(shared, &extraction.save_as, value.clone());
    }
}

async fn run_mcp_call(shared: &Arc<Shared>, spec: McpCallStep, context: &StepContext) {
    let Some(config) = mcp_server_config(shared, spec.server_index, &spec.tool) else {
        return;
    };
    let arguments = expand_value_with_vars(shared, &spec.arguments, context);
    let outcome = mcp_client::call_tool(&config, &spec.tool, arguments).await;
    match outcome {
        Ok(outcome) => {
            if spec.expect_error != outcome.is_error {
                shared.violation(format!(
                    "mcp call {} error expectation mismatch: {}",
                    spec.tool, outcome.text
                ));
            }
            if let Some(name) = spec.save_text_as.as_deref() {
                store_var(shared, name, Value::String(outcome.text.clone()));
            }
            if !spec.extract.is_empty() {
                match serde_json::from_str::<Value>(&outcome.text) {
                    Ok(parsed) => extract_vars(shared, &parsed, &spec.extract, &spec.tool),
                    Err(_) => shared.violation(format!(
                        "mcp call {} output was not extractable JSON: {}",
                        spec.tool, outcome.text
                    )),
                }
            }
            if let Some(kind) = spec.record_as.as_deref() {
                shared.record(
                    kind,
                    json!({
                        "tool": spec.tool,
                        "text": outcome.text,
                        "is_error": outcome.is_error,
                        "rpc_error": outcome.rpc_error,
                    }),
                );
            }
        }
        Err(error) => {
            if !spec.expect_error {
                shared.violation(format!("mcp call {} failed: {error}", spec.tool));
            }
            if let Some(kind) = spec.record_as.as_deref() {
                shared.record(kind, json!({"tool": spec.tool, "transport_error": error}));
            }
        }
    }
}

async fn run_mcp_request(shared: &Arc<Shared>, spec: McpRequestStep, context: &StepContext) {
    let Some(config) = mcp_server_config(shared, spec.server_index, &spec.method) else {
        return;
    };
    let params = expand_value_with_vars(shared, &spec.params, context);
    let outcome = mcp_client::request(&config, &spec.method, params).await;
    match outcome {
        Ok(response) => {
            let is_error = response.get("error").is_some()
                || response
                    .get("result")
                    .and_then(|result| result.get("isError"))
                    .and_then(Value::as_bool)
                    == Some(true);
            if spec.expect_error != is_error {
                shared.violation(format!(
                    "mcp request {} error expectation mismatch: {response}",
                    spec.method
                ));
            }
            if let Some(name) = spec.save_response_as.as_deref() {
                store_var(shared, name, response.clone());
            }
            if let Some(kind) = spec.record_as.as_deref() {
                shared.record(kind, json!({"method": spec.method, "response": response}));
            }
        }
        Err(error) => {
            if !spec.expect_error {
                shared.violation(format!("mcp request {} failed: {error}", spec.method));
            }
            if let Some(kind) = spec.record_as.as_deref() {
                shared.record(
                    kind,
                    json!({"method": spec.method, "transport_error": error}),
                );
            }
        }
    }
}

async fn run_mcp_http_probe(shared: &Arc<Shared>, spec: McpHttpProbeStep) {
    let Some(config) = mcp_server_config(shared, spec.server_index, "http_probe") else {
        return;
    };
    let headers = spec
        .headers
        .iter()
        .map(|header| (header.name.clone(), header.value.clone()))
        .collect::<Vec<_>>();
    let body = spec.body.clone().unwrap_or_default();
    let outcome = mcp_client::raw_http_request(
        &config,
        &spec.method,
        &spec.path,
        &headers,
        &body,
        mcp_client::RawHttpFraming {
            use_config_auth: spec.use_config_auth,
            content_type: spec.content_type,
            content_length: spec.content_length,
            chunked: spec.chunked,
        },
    )
    .await;
    match outcome {
        Ok(outcome) => {
            if outcome.status != spec.expect_status {
                shared.violation(format!(
                    "http probe status mismatch: got {} expected {} body {}",
                    outcome.status, spec.expect_status, outcome.body
                ));
            }
            if let Some(needle) = spec.expect_body_contains.as_deref()
                && !outcome.body.contains(needle)
            {
                shared.violation(format!(
                    "http probe body missing {needle:?}: {}",
                    outcome.body
                ));
            }
            if let Some(kind) = spec.record_as.as_deref() {
                shared.record(
                    kind,
                    json!({"status": outcome.status, "body": outcome.body}),
                );
            }
        }
        Err(error) => shared.violation(format!("http probe failed: {error}")),
    }
}

fn run_extract_prompt(shared: &Arc<Shared>, spec: ExtractPromptStep, context: &StepContext) {
    let Some(payload) = extract_embedded_json(&context.prompt_text) else {
        shared.violation("prompt did not contain an embedded JSON payload");
        return;
    };
    let Some(value) = json_pointer(&payload, &spec.pointer) else {
        shared.violation(format!(
            "prompt extraction {} missing in {payload}",
            spec.pointer
        ));
        return;
    };
    store_var(shared, &spec.save_as, value.clone());
}
