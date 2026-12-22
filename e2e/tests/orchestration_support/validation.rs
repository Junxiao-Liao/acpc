use acpc_e2e::fake_acp_spec::{McpRequestStep, Step};
use serde_json::{Value, json};

pub fn validation_request(tool: &str, arguments: Value, record_as: &str) -> Step {
    Step::McpRequest(McpRequestStep {
        method: "tools/call".into(),
        params: json!({"name": tool, "arguments": arguments}),
        record_as: Some(record_as.into()),
        expect_error: true,
        ..McpRequestStep::default()
    })
}

pub fn assert_rpc_validation(lead_rows: &[Value], kind: &str, needle: &str) {
    let row = lead_rows
        .iter()
        .find(|row| row["kind"].as_str() == Some(kind))
        .unwrap_or_else(|| panic!("validation record {kind} missing"));
    let response = &row["response"];
    assert_eq!(
        response["error"]["code"].as_i64(),
        Some(-32602),
        "validation {kind} RPC code mismatch: {response}"
    );
    let message = response["error"]["message"].as_str().unwrap_or_default();
    assert!(
        message.contains(needle),
        "validation {kind} message missing {needle:?}: {message}"
    );
}

pub fn assert_tool_error(lead_rows: &[Value], kind: &str, needle: &str) {
    let row = lead_rows
        .iter()
        .find(|row| row["kind"].as_str() == Some(kind))
        .unwrap_or_else(|| panic!("tool error record {kind} missing"));
    assert_eq!(
        row["is_error"].as_bool(),
        Some(true),
        "{kind} was not a tool error"
    );
    let text = row["text"].as_str().unwrap_or_default();
    assert!(
        text.contains(needle),
        "{kind} text missing {needle:?}: {text}"
    );
}
