pub use acpc_e2e::acpc_world::{AcpcWorld, run_capture};
pub use acpc_e2e::fake_acp_spec::{
    ExtractPromptStep, FakeVersion, HttpHeaderSpec, McpCallStep, McpHttpProbeStep, PromptScript,
    Step, VarExtraction, finish, text,
};
pub use acpc_e2e::orchestration_support::surface::{assert_mcp_surface, surface_request};
pub use acpc_e2e::orchestration_support::validation::{
    assert_rpc_validation, assert_tool_error, validation_request,
};
pub use acpc_e2e::orchestration_support::{
    assert_logs_clean, orchestration_scenario, read_jsonl, simple_join_worker,
    wait_until_workers_answered,
};
pub use acpc_protocol::orchestration::{
    AssignmentLifecycle, AssignmentOutcomeStatus, CancelSubagentOutput, DelegateOutput,
    SubagentOutcome,
};
pub use anyhow::Context;
pub use regex::Regex;
pub use serde_json::{Value, json};
pub use std::{fs, path::Path};

pub fn surface_validation_steps() -> Vec<Step> {
    vec![
        surface_request("initialize", "surface_initialize"),
        surface_request("tools/list", "surface_tools"),
        validation_request("unknown_operation", &json!({}), "validation_unknown_tool"),
        validation_request("delegate", &json!({}), "validation_delegate_neither"),
        validation_request(
            "delegate",
            &json!({"task":"alpha task","tasks":[{"task":"beta task"}]}),
            "validation_delegate_both",
        ),
        validation_request(
            "delegate",
            &json!({"tasks":[]}),
            "validation_delegate_empty_tasks",
        ),
        validation_request(
            "delegate",
            &json!({"tasks":[{"task":"  "}]}),
            "validation_delegate_empty_task",
        ),
        validation_request(
            "delegate",
            &json!({"tasks":[{"task":"alpha task","label":"bad\nlabel"}]}),
            "validation_delegate_control_label",
        ),
        validation_request(
            "delegate",
            &json!({"label":"alpha","tasks":[{"task":"beta task"}]}),
            "validation_delegate_label_with_tasks",
        ),
        validation_request(
            "delegate",
            &json!({"tasks":[{"task":"alpha task"}],"unexpected":true}),
            "validation_delegate_unknown_key",
        ),
        validation_request(
            "delegate",
            &json!({"tasks":[{"task":"x".repeat(256 * 1024 + 1)}]}),
            "validation_delegate_oversized_task",
        ),
        validation_request(
            "delegate",
            &json!({"tasks":(0..65).map(|index| json!({"task":format!("task {index}")})).collect::<Vec<_>>()}),
            "validation_delegate_too_many",
        ),
        validation_request(
            "resolve_subagent_review",
            &json!({"ticket":"nonexistent-ticket","response":{"decision":"allow_once","content":null}}),
            "validation_review_shape",
        ),
        validation_request(
            "resolve_subagent_review",
            &json!({"ticket":"nonexistent-ticket","response":{"decision":"allow_once","content":{}}}),
            "validation_review_non_answer_content",
        ),
        validation_request(
            "resolve_subagent_review",
            &json!({"ticket":"nonexistent-ticket","response":{"decision":"answer"}}),
            "validation_review_answer_missing_content",
        ),
        validation_request("cancel_subagent", &json!({}), "validation_cancel_missing"),
        validation_request(
            "cancel_subagent",
            &json!({"handle":"  "}),
            "validation_cancel_blank",
        ),
        validation_request(
            "cancel_subagent",
            &json!({"handle":"h".repeat(129)}),
            "validation_cancel_too_long",
        ),
        Step::McpCall(McpCallStep {
            tool: "cancel_subagent".into(),
            arguments: json!({"handle":"unknown-handle"}),
            record_as: Some("cancel_unknown".into()),
            expect_error: true,
            ..McpCallStep::default()
        }),
        Step::McpCall(McpCallStep {
            tool: "resolve_subagent_review".into(),
            arguments: json!({"ticket":"nonexistent-ticket","response":{"decision":"allow_once"}}),
            record_as: Some("resolve_unknown".into()),
            expect_error: true,
            ..McpCallStep::default()
        }),
        Step::McpCall(McpCallStep {
            tool: "resolve_subagent_review".into(),
            arguments: json!({"ticket":"nonexistent-ticket","response":{"decision":"answer","content":{"text":"ok"}}}),
            record_as: Some("resolve_answer_unknown".into()),
            expect_error: true,
            ..McpCallStep::default()
        }),
    ]
}

pub fn assert_validation_records(lead_rows: &[Value]) {
    assert_mcp_surface(lead_rows);
    for (record, expected) in [
        ("validation_unknown_tool", "Unknown tool: unknown_operation"),
        (
            "validation_delegate_neither",
            "missing required key 'tasks'",
        ),
        ("validation_delegate_both", "move task into 'tasks[]'"),
        (
            "validation_delegate_empty_tasks",
            "provide 'tasks' (non-empty array of assignments)",
        ),
        (
            "validation_delegate_empty_task",
            "task must be a non-empty string",
        ),
        ("validation_delegate_control_label", "control characters"),
        (
            "validation_delegate_label_with_tasks",
            "move label into 'tasks[]'",
        ),
        (
            "validation_delegate_unknown_key",
            "unknown argument(s): unexpected",
        ),
        ("validation_delegate_oversized_task", "262144-byte limit"),
        ("validation_delegate_too_many", "at most 64 assignments"),
        ("validation_review_shape", "review response"),
        ("validation_review_non_answer_content", "review response"),
        (
            "validation_review_answer_missing_content",
            "answer content must be a JSON object",
        ),
        ("validation_cancel_missing", "missing required key 'handle'"),
        (
            "validation_cancel_blank",
            "non-empty text without control characters",
        ),
        (
            "validation_cancel_too_long",
            "non-empty text without control characters",
        ),
    ] {
        assert_rpc_validation(lead_rows, record, expected);
    }
    assert_tool_error(lead_rows, "cancel_unknown", "unknown child handle");
    assert_tool_error(lead_rows, "resolve_unknown", "not pending");
    assert_tool_error(lead_rows, "resolve_answer_unknown", "not pending");
}
