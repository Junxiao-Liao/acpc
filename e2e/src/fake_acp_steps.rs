use std::sync::Arc;

use serde_json::{Value, json};

use crate::fake_acp_engine::{Shared, StepContext, expand};
use crate::fake_acp_spec::{
    ElicitStep, FakeVersion, McpCallStep, PermissionStep, Step, standard_permission_options,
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
                    "content": {"type": "text", "text": expand(&text, context)},
                }),
            );
        }
        Step::Chunks { pieces, message_id } => {
            for piece in pieces {
                let mut update = json!({
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": expand(&piece, context)},
                });
                if let Some(message_id) = message_id.as_deref() {
                    update["messageId"] = json!(expand(message_id, context));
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
                    "messageId": expand(&message_id, context),
                    "content": content,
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
        Step::Notice {
            severity,
            title,
            description,
        } => {
            let mut update = json!({
                "sessionUpdate": "notice",
                "severity": severity,
                "title": expand(&title, context),
            });
            if let Some(description) = description {
                update["description"] = json!(expand(&description, context));
            }
            shared.notify(&context.session_id, update);
        }
        Step::Permission(spec) => run_permission(shared, spec, context).await,
        Step::Elicit(spec) => run_elicit(shared, spec, context).await,
        Step::McpCall(spec) => run_mcp_call(shared, spec).await,
        Step::WriteFile { path, content } => {
            let _ = std::fs::write(expand(&path, context), expand(&content, context));
        }
        Step::WaitFile { path, timeout_ms } => {
            let path = expand(&path, context);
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
        Step::Stderr { text } => {
            eprintln!("{}", expand(&text, context));
        }
        Step::Delay { ms } => {
            tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
        }
        Step::Record { kind, data } => {
            shared.record(&kind, data);
        }
        Step::Exit { code } => {
            shared.request_exit(code);
        }
        Step::CloseStdout => {
            crate::fake_acp_engine::close_stdout_now();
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
    let command = spec.command.clone().unwrap_or_default();
    match shared.scenario.version {
        FakeVersion::V1 => {
            if spec.bare {
                return json!({
                    "sessionId": context.session_id,
                });
            }
            let tool_call = spec.tool_call.clone().unwrap_or_else(|| {
                json!({
                    "toolCallId": format!("call-{}", spec.id),
                    "kind": "execute",
                    "title": spec.title,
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
            let subject = spec.subject.clone().unwrap_or_else(
                || json!({"type": "command", "command": command, "cwd": context.cwd}),
            );
            json!({
                "sessionId": context.session_id,
                "title": spec.title,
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
}

async fn run_elicit(shared: &Arc<Shared>, spec: ElicitStep, context: &StepContext) {
    let mut params = json!({
        "sessionId": context.session_id,
        "mode": spec.mode,
        "message": spec.message,
    });
    if let Some(schema) = spec.requested_schema.clone() {
        params["requestedSchema"] = schema;
    }
    if let Some(url) = spec.url.clone() {
        params["url"] = serde_json::Value::String(url);
    }
    if let Some(elicitation_id) = spec.elicitation_id.clone() {
        params["elicitationId"] = serde_json::Value::String(elicitation_id);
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

async fn run_mcp_call(shared: &Arc<Shared>, spec: McpCallStep) {
    let configs = shared
        .mcp_servers
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    let Some(config) = configs.get(spec.server_index).cloned() else {
        shared.violation(format!(
            "mcp server {} missing for {}",
            spec.server_index, spec.tool
        ));
        return;
    };
    let outcome = mcp_client::call_tool(&config, &spec.tool, spec.arguments.clone()).await;
    match outcome {
        Ok(outcome) => {
            if spec.expect_error != outcome.is_error {
                shared.violation(format!(
                    "mcp call {} error expectation mismatch: {}",
                    spec.tool, outcome.text
                ));
            }
            if let Some(name) = spec.save_text_as.as_deref() {
                shared
                    .vars
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .insert(name.to_owned(), outcome.text.clone());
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
