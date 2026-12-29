use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::fake_acp_runtime::{Shared, StepContext, expand_value_with_vars, extract_embedded_json};
use crate::fake_acp_subagent_update::extract_subagent_update;
use crate::fake_acp_spec::{McpCallStep, McpHttpProbeStep, McpRequestStep};
use crate::fake_acp_steps::{extract_vars, store_var};
use crate::mcp_client;

fn mcp_server_config(shared: &Shared, index: usize, label: &str) -> Option<Value> {
    let configs = shared
        .mcp_servers
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    let config = configs.get(index).cloned();
    if config.is_none() {
        shared.violation(format!("mcp server {index} missing for {label}"));
    }
    config
}

pub(crate) async fn run_mcp_call(shared: &Arc<Shared>, spec: &McpCallStep, context: &StepContext) {
    let Some(config) = mcp_server_config(shared, spec.server_index, &spec.tool) else {
        return;
    };
    let arguments = expand_value_with_vars(shared, &spec.arguments, context);
    tokio::time::sleep(Duration::from_millis(spec.thinking_ms)).await;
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
                    &json!({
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
                shared.record(kind, &json!({"tool": spec.tool, "transport_error": error}));
            }
        }
    }
}

pub(crate) async fn allow_reviews(shared: &Arc<Shared>, context: &StepContext) {
    let payload = extract_subagent_update(&context.prompt_text)
        .or_else(|| extract_embedded_json(&context.prompt_text))
        .unwrap_or_default();
    for review in payload["reviews"].as_array().into_iter().flatten() {
        let call = McpCallStep {
            tool: "resolve_subagent_review".into(),
            arguments: json!({
                "ticket": review["ticket"],
                "response": {"decision": "allow_once"},
            }),
            ..McpCallStep::default()
        };
        run_mcp_call(shared, &call, context).await;
    }
}

pub(crate) async fn run_mcp_request(
    shared: &Arc<Shared>,
    spec: &McpRequestStep,
    context: &StepContext,
) {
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
                shared.record(kind, &json!({"method": spec.method, "response": response}));
            }
        }
        Err(error) => {
            if !spec.expect_error {
                shared.violation(format!("mcp request {} failed: {error}", spec.method));
            }
            if let Some(kind) = spec.record_as.as_deref() {
                shared.record(
                    kind,
                    &json!({"method": spec.method, "transport_error": error}),
                );
            }
        }
    }
}

pub(crate) async fn run_mcp_http_probe(shared: &Arc<Shared>, spec: &McpHttpProbeStep) {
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
                    &json!({"status": outcome.status, "body": outcome.body}),
                );
            }
        }
        Err(error) => shared.violation(format!("http probe failed: {error}")),
    }
}
