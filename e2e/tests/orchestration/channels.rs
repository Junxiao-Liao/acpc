use std::path::Path;

use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{
    ExtractPromptStep, FakeVersion, McpCallStep, PromptScript, Step, VarExtraction, finish,
};
use acpc_e2e::orchestration_support::surface::{assert_mcp_surface, surface_request};
use acpc_e2e::orchestration_support::{
    assert_logs_clean, orchestration_capability_scenario, orchestration_scenario, read_jsonl,
    simple_join_worker, wait_until_workers_answered,
};
use serde_json::{Value, json};

fn delegate_batch_steps(gate: &Path) -> Vec<Step> {
    let mut steps = vec![
        surface_request("initialize", "surface_initialize"),
        surface_request("tools/list", "surface_tools"),
        Step::McpCall(McpCallStep {
            tool: "delegate".into(),
            arguments: json!({"tasks":[
                {"label":"alpha","task":"alpha task"},
                {"label":"beta","task":"beta task"}
            ]}),
            extract: vec![VarExtraction {
                pointer: "/delegated/1/handle".into(),
                save_as: "beta_handle".into(),
            }],
            record_as: Some("delegate".into()),
            ..McpCallStep::default()
        }),
        Step::McpCall(McpCallStep {
            tool: "cancel_subagent".into(),
            arguments: json!({"handle":"{{var:beta_handle}}"}),
            record_as: Some("cancel".into()),
            ..McpCallStep::default()
        }),
        Step::WriteFile {
            path: gate.display().to_string(),
            content: "release".into(),
        },
    ];
    steps.extend(wait_until_workers_answered(gate, &["alpha task"]));
    steps.push(finish());
    steps
}

fn join_prompt() -> PromptScript {
    PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![
            Step::GoOnWhenEveryAgentReported,
            Step::ExtractPrompt(ExtractPromptStep {
                pointer: "/".into(),
                save_as: "join_payload".into(),
            }),
            Step::Record {
                kind: "join".into(),
                data: json!({"payload":"{{var:join_payload}}"}),
            },
            Step::Text {
                text: "stdio final".into(),
            },
            Step::Finish { stop_reason: None },
        ],
    }
}

fn assert_stdio_server_config(new: &Value, version: FakeVersion) {
    let servers = new["mcp_servers"].as_array().expect("mcp servers");
    assert_eq!(servers.len(), 1, "stdio server config mismatch: {new}");
    let expected_type = if version == FakeVersion::V2 {
        Value::String("stdio".into())
    } else {
        Value::Null
    };
    assert_eq!(servers[0]["type"], expected_type);
    assert_eq!(servers[0]["command_absolute"].as_bool(), Some(true));
    assert_eq!(servers[0]["args"], json!(["_mcp"]));
    let env_names = servers[0]["env_names"]
        .as_array()
        .expect("stdio env names")
        .iter()
        .filter_map(|name| name.as_str())
        .collect::<Vec<_>>();
    for required in ["ACPC_SUBAGENT_SOCK", "ACPC_SUBAGENT_TOKEN"] {
        assert!(
            env_names.contains(&required),
            "stdio MCP config missing {required}: {env_names:?}"
        );
    }
    assert!(
        !env_names.contains(&"PATH"),
        "stdio MCP config leaked PATH: {env_names:?}"
    );
}

async fn stdio_batch_cancel_join(version: FakeVersion, null_capabilities: bool) {
    let world = AcpcWorld::new();
    let gate = world.workspace.join("worker-gate");
    let (mut lead, lead_log, lead_records) =
        orchestration_capability_scenario(&world, "lead", version, true, false, true);
    lead.capabilities.mcp_capabilities_null = null_capabilities;
    lead.prompts = vec![
        PromptScript {
            expect_text: Some("root task".into()),
            ack: None,
            steps: delegate_batch_steps(&gate),
        },
        join_prompt(),
    ];
    let (mut worker, worker_log, worker_records) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompts = vec![simple_join_worker(&gate)];
    worker.capabilities.additional_directories = true;
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let shared = world.path("shared");
    std::fs::create_dir(&shared).expect("shared folder");
    let shared = dunce::canonicalize(&shared).expect("shared folder path");
    let added = world
        .run(&["config", "add-dir", &shared.display().to_string()], 10)
        .await;
    assert!(added.success(), "{added:?}");
    let completed = world
        .prompt_extra(
            "lead",
            "root task",
            &["--worker", "worker", "--allow-automated-workers"],
        )
        .await;
    assert!(
        completed.success(),
        "stdio orchestration failed: stderr={}\nlead-log={}\nworker-log={}",
        completed.stderr,
        std::fs::read_to_string(&lead_log).unwrap_or_default(),
        std::fs::read_to_string(&worker_log).unwrap_or_default()
    );
    assert_eq!(completed.stdout, "stdio final");
    assert_logs_clean(&[lead_log, worker_log]);
    let lead_rows = read_jsonl(&lead_records);
    let worker_rows = read_jsonl(&worker_records);
    assert_mcp_surface(&lead_rows);
    let new = lead_rows
        .iter()
        .find(|row| row["kind"].as_str() == Some("session_new"))
        .expect("lead session_new record");
    assert_stdio_server_config(new, version);
    let join = lead_rows
        .iter()
        .find(|row| row["kind"].as_str() == Some("join"))
        .expect("join record");
    let outcomes = join["payload"]["outcomes"]
        .as_array()
        .expect("join outcomes");
    assert_eq!(
        outcomes.len(),
        2,
        "join outcome mismatch: {}",
        join["payload"]
    );
    assert!(
        outcomes
            .iter()
            .any(|outcome| outcome["label"].as_str() == Some("alpha")
                && outcome["status"].as_str() == Some("done")),
        "alpha outcome missing: {}",
        join["payload"]
    );
    assert!(
        outcomes
            .iter()
            .any(|outcome| outcome["label"].as_str() == Some("beta")
                && outcome["status"].as_str() == Some("cancelled")),
        "beta cancellation missing: {}",
        join["payload"]
    );
    let worker_news: Vec<&Value> = worker_rows
        .iter()
        .filter(|row| row["kind"].as_str() == Some("session_new"))
        .collect();
    assert_eq!(worker_news.len(), 2, "worker session count mismatch");
    for opened in worker_news {
        assert_eq!(opened["additional_directories"], json!([shared]));
    }
}

#[tokio::test]
async fn stdio_v1_batch_cancel_join() {
    stdio_batch_cancel_join(FakeVersion::V1, false).await;
}

#[tokio::test]
async fn stdio_v2_batch_cancel_join() {
    stdio_batch_cancel_join(FakeVersion::V2, false).await;
}

#[tokio::test]
async fn stdio_null_capabilities_defaults_to_supported() {
    stdio_batch_cancel_join(FakeVersion::V1, true).await;
}
