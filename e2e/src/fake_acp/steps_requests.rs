use std::sync::Arc;

use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::fake_acp_runtime::{Shared, StepContext, expand_value_with_vars, expand_with_vars};
use crate::fake_acp_spec::{ElicitStep, FakeVersion, PermissionStep, standard_permission_options};
use crate::waiting::LONGER_THAN_A_TEST_WAITS;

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
        .map_or_default(|command| expand_with_vars(shared, command, context));
    match shared.scenario.version {
        FakeVersion::V1 => {
            if spec.bare {
                return json!({
                    "sessionId": context.session_id,
                });
            }
            let tool_call = spec.tool_call.as_ref().map_or_else(
                || {
                    json!({
                        "toolCallId": format!("call-{}", spec.id),
                        "kind": "execute",
                        "title": expand_with_vars(shared, &spec.title, context),
                        "rawInput": {"command": command, "shell": "sh"},
                    })
                },
                |value| expand_value_with_vars(shared, value, context),
            );
            json!({
                "sessionId": context.session_id,
                "toolCall": tool_call,
                "options": option_values,
            })
        }
        FakeVersion::V2 => {
            let subject = spec.subject.as_ref().map_or_else(
                || json!({"type": "command", "command": command, "cwd": context.cwd}),
                |value| expand_value_with_vars(shared, value, context),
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

fn elicitation_frame(shared: &Shared, spec: &ElicitStep, context: &StepContext) -> Value {
    let mut params = json!({
        "sessionId": context.session_id,
        "mode": spec.mode,
        "message": expand_with_vars(shared, &spec.message, context),
    });
    if let Some(schema) = spec.requested_schema.as_ref() {
        params["requestedSchema"] = expand_value_with_vars(shared, schema, context);
    }
    if let Some(url) = spec.url.as_deref() {
        params["url"] = Value::String(expand_with_vars(shared, url, context));
    }
    if let Some(elicitation_id) = spec.elicitation_id.as_deref() {
        params["elicitationId"] = Value::String(expand_with_vars(shared, elicitation_id, context));
    }
    params
}

async fn successful_response(
    shared: &Shared,
    receiver: oneshot::Receiver<Value>,
    request: &str,
    expect_error_code: Option<i64>,
) -> Option<Value> {
    let Ok(Ok(response)) = tokio::time::timeout(LONGER_THAN_A_TEST_WAITS, receiver).await else {
        shared.violation(format!("{request} response missing"));
        return None;
    };
    if let Some(expected_code) = expect_error_code {
        let code = response
            .get("error")
            .and_then(|error| error.get("code"))
            .and_then(Value::as_i64);
        if code != Some(expected_code) {
            shared.violation(format!("{request} error mismatch: {response}"));
        }
        return None;
    }
    if response.get("error").is_some() {
        shared.violation(format!("{request} errored: {response}"));
        return None;
    }
    Some(response)
}

pub(crate) async fn run_permission(
    shared: &Arc<Shared>,
    spec: &PermissionStep,
    context: &StepContext,
) {
    let params = permission_frame(shared, spec, context);
    let receiver = shared.request(&spec.id, "session/request_permission", &params);
    if spec.no_wait {
        return;
    }
    let request = format!("permission {}", spec.id);
    let Some(response) =
        successful_response(shared, receiver, &request, spec.expect_error_code).await
    else {
        return;
    };
    let outcome = response
        .get("result")
        .and_then(|result| result.get("outcome"))
        .cloned()
        .unwrap_or_else(|| json!({}));
    if let Some(expected) = spec.expect_outcome.as_deref()
        && outcome.get("outcome").and_then(Value::as_str) != Some(expected)
    {
        shared.violation(format!("{request} outcome mismatch: {outcome}"));
    }
    if let Some(expected) = spec.expect_option_id.as_deref()
        && outcome.get("optionId").and_then(Value::as_str) != Some(expected)
    {
        shared.violation(format!("{request} option mismatch: {outcome}"));
    }
    if let Some(expected) = spec.expect_reason_contains.as_deref() {
        let reason = response
            .get("result")
            .and_then(|result| result.get("_meta"))
            .and_then(|meta| meta.get("reason"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !reason.contains(expected) {
            shared.violation(format!("{request} reason mismatch: {response}"));
        }
    }
}

pub(crate) async fn run_elicit(shared: &Arc<Shared>, spec: &ElicitStep, context: &StepContext) {
    let params = elicitation_frame(shared, spec, context);
    let receiver = shared.request(&spec.id, "elicitation/create", &params);
    let request = format!("elicitation {}", spec.id);
    let Some(response) =
        successful_response(shared, receiver, &request, spec.expect_error_code).await
    else {
        return;
    };
    let result = response.get("result").cloned().unwrap_or_else(|| json!({}));
    if let Some(expected) = spec.expect_action.as_deref()
        && result.get("action").and_then(Value::as_str) != Some(expected)
    {
        shared.violation(format!("{request} action mismatch: {result}"));
    }
    if let Some(expected) = spec.expect_content.as_ref()
        && result.get("content") != Some(expected)
    {
        shared.violation(format!("{request} content mismatch: {result}"));
    }
}
