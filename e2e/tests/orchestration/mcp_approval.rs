use acpc_e2e::orchestration_support::{assert_logs_clean, orchestration_scenario, read_jsonl};
use acpc_e2e::{
    acpc_world::AcpcWorld,
    fake_acp_spec::{
        ElicitStep, FakeVersion, McpCallStep, McpRequestStep, PermissionStep, PromptScript, Step,
        finish, text,
    },
};
use anyhow::Context;
use serde_json::{Value, json};

const WORKER_REPORT: &str = "leaf replied through automatic join";
const MIDDLE_REPORT: &str = "middle relayed leaf reply";
const FINAL: &str = "lead relayed middle reply";

fn delegate(label: &str, task: &str) -> Step {
    Step::McpCall(McpCallStep {
        tool: "delegate".into(),
        arguments: json!({"tasks":[{"label":label,"task":task}]}),
        ..McpCallStep::default()
    })
}

fn script(input: Option<&str>, steps: Vec<Step>) -> PromptScript {
    PromptScript {
        expect_text: input.map(str::to_owned),
        ack: None,
        steps,
    }
}

fn relay(expected: &str, report: &str) -> PromptScript {
    script(
        None,
        vec![
            Step::ExpectPromptContains {
                text: expected.into(),
            },
            text(report),
            finish(),
        ],
    )
}

fn approval(id: &str, shape: Value) -> Step {
    let mut tool = shape;
    tool["toolCallId"] = json!(id);
    tool["title"] = json!("Delegate fixture work");
    tool["kind"] = json!("mcp");
    Step::Permission(PermissionStep {
        id: id.into(),
        tool_call: Some(tool),
        expect_outcome: Some("selected".into()),
        expect_option_id: Some("once".into()),
        ..PermissionStep::default()
    })
}

fn approval_shape_prompts() -> Vec<PromptScript> {
    vec![
        script(
            Some("coordinate fixture probes"),
            vec![
                approval(
                    "named-server",
                    json!({"name":"call_mcp_tool","rawInput":{"ServerName":"acpc-subagents","ToolName":"delegate","Arguments":{"task":"inspect fixture"}}}),
                ),
                approval(
                    "inference-name",
                    json!({"rawInput":{"task":"inspect fixture"},"_meta":{"cognition.ai/inferenceToolName":"mcp__acpc-subagents__delegate"}}),
                ),
                approval(
                    "underscored-server",
                    json!({"rawInput":{"handle":"missing-handle"},"_meta":{"cognition.ai/inferenceToolName":"mcp__acpc_subagents__cancel_subagent"}}),
                ),
                Step::Elicit(ElicitStep {
                    id: "builtin-mcp-consent".into(),
                    mode: "form".into(),
                    message: "Allow MCP tool delegate on server acpc-subagents?".into(),
                    requested_schema: Some(
                        json!({"type":"object","properties":{"decision":{"type":"string","enum":["deny","allow"]}},"required":["decision"]}),
                    ),
                    expect_action: Some("accept".into()),
                    expect_content: Some(json!({"decision":"allow"})),
                    ..ElicitStep::default()
                }),
                Step::McpRequest(McpRequestStep {
                    method: "tools/call".into(),
                    params: json!({"name":"delegate","arguments":{"label":"malformed"}}),
                    expect_error: true,
                    record_as: Some("malformed".into()),
                    ..McpRequestStep::default()
                }),
                delegate("leaf", "inspect fixture"),
                finish(),
            ],
        ),
        relay(WORKER_REPORT, MIDDLE_REPORT),
    ]
}

#[tokio::test]
async fn middle_builtin_mcp_approval_shapes_do_not_open_user_decisions() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut lead, lead_log, _) = orchestration_scenario(&world, "lead", FakeVersion::V2, true);
    lead.prompts = vec![
        script(
            Some("test builtin MCP approval shapes"),
            vec![
                delegate("coordinator", "coordinate fixture probes"),
                finish(),
            ],
        ),
        relay(MIDDLE_REPORT, FINAL),
    ];
    let (mut middle, middle_log, middle_records) =
        orchestration_scenario(&world, "middle", FakeVersion::V1, true);
    middle.reject_unmatched_responses = true;
    middle.prompts = approval_shape_prompts();
    let (mut worker, worker_log, worker_records) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompts = vec![script(
        Some("inspect fixture"),
        vec![text(WORKER_REPORT), finish()],
    )];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("middle", &middle, false);
    world.seed_fake_harness_as("worker", &worker, false);
    let completed = world
        .prompt_extra(
            "lead",
            "test builtin MCP approval shapes",
            &[
                "--middle",
                "middle",
                "--worker",
                "worker",
                "--allow-automated-workers",
            ],
        )
        .await;
    assert!(completed.success(), "{completed:?}");
    assert_eq!(completed.stdout, FINAL);
    assert_logs_clean(&[lead_log, middle_log, worker_log]);
    let rows = read_jsonl(&middle_records);
    let malformed = &rows
        .iter()
        .find(|row| row["kind"] == "malformed")
        .context("missing malformed delegation response")?["response"]["error"];
    assert_eq!(malformed["code"], -32602);
    let message = malformed["message"]
        .as_str()
        .context("missing validation message")?;
    assert!(message.contains("tasks"), "{malformed}");
    assert_eq!(
        read_jsonl(&worker_records)
            .iter()
            .filter(|row| row["kind"] == "prompt")
            .count(),
        1
    );
    let id = completed.session_id().context("missing logical id")?;
    let replay = world.replay_events(&id, None).await;
    assert_eq!(
        replay
            .iter()
            .filter(|row| row["kind"] == "prompt_finished")
            .count(),
        1
    );
    assert!(
        !replay.iter().any(|row| matches!(
            row["kind"].as_str(),
            Some(
                "permission_requested"
                    | "permission_resolved"
                    | "elicitation_requested"
                    | "elicitation_resolved"
            )
        )),
        "builtin MCP approvals reached the user: {replay:?}"
    );
    Ok(())
}
