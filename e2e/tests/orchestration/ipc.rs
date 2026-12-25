use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{
    EnvExpectation, ExtractPromptStep, FakeVersion, PermissionStep, PromptScript, Step,
    VarExtraction, WorkerCommandStep,
};
use acpc_e2e::orchestration_support::{
    assert_logs_clean, orchestration_capability_scenario, orchestration_scenario, prompt_file,
    read_jsonl, simple_join_worker, wait_until_workers_reported,
};
use serde_json::{Value, json};

fn tasks_json() -> String {
    serde_json::to_string(&json!([
        {"label":"alpha","task":"alpha task"},
        {"label":"beta","task":"beta task"}
    ]))
    .expect("tasks json")
}

fn ipc_lead_steps(gate: &std::path::Path) -> Vec<Step> {
    let tasks = tasks_json();
    let mut steps = vec![
        Step::Permission(PermissionStep {
            id: "delegation-permission".into(),
            title: "Run delegation helper".into(),
            command: Some(format!("acpc-worker delegate --tasks-json '{tasks}'")),
            expect_outcome: Some("selected".into()),
            expect_option_id: Some("once".into()),
            ..PermissionStep::default()
        }),
        Step::WorkerCommand(WorkerCommandStep {
            args: vec!["delegate".into(), "--tasks-json".into(), tasks],
            extract: vec![
                VarExtraction {
                    pointer: "/delegated/0/handle".into(),
                    save_as: "alpha_handle".into(),
                },
                VarExtraction {
                    pointer: "/delegated/1/handle".into(),
                    save_as: "beta_handle".into(),
                },
            ],
            record_as: Some("ipc_delegate".into()),
            ..WorkerCommandStep::default()
        }),
        Step::WorkerCommand(WorkerCommandStep {
            args: vec![
                "delegate".into(),
                "--task".into(),
                "unauthorized task".into(),
            ],
            env: vec![EnvExpectation {
                name: "ACPC_SUBAGENT_TOKEN".into(),
                value: "wrong-token".into(),
            }],
            expect_success: false,
            expect_stderr_contains: Some("invalid subagent token".into()),
            record_as: Some("ipc_wrong_token".into()),
            ..WorkerCommandStep::default()
        }),
        Step::WorkerCommand(WorkerCommandStep {
            args: vec!["cancel".into(), "unknown-handle".into()],
            expect_success: false,
            expect_stderr_contains: Some("unknown child handle".into()),
            record_as: Some("ipc_cancel_unknown".into()),
            ..WorkerCommandStep::default()
        }),
        Step::WorkerCommand(WorkerCommandStep {
            args: vec!["cancel".into(), "{{var:beta_handle}}".into()],
            record_as: Some("ipc_cancel".into()),
            ..WorkerCommandStep::default()
        }),
        Step::WorkerCommand(WorkerCommandStep {
            args: vec!["cancel".into(), "{{var:beta_handle}}".into()],
            record_as: Some("ipc_cancel_again".into()),
            ..WorkerCommandStep::default()
        }),
        Step::WriteFile {
            path: gate.display().to_string(),
            content: "release".into(),
        },
    ];
    steps.extend(wait_until_workers_reported(gate, &["alpha task"]));
    steps.extend([
        Step::Text {
            text: "Delegation started.\n".into(),
        },
        Step::Finish { stop_reason: None },
    ]);
    steps
}

fn ipc_join_prompt() -> PromptScript {
    PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![
            Step::ExtractPrompt(ExtractPromptStep {
                pointer: "/".into(),
                save_as: "join_payload".into(),
            }),
            Step::Record {
                kind: "join".into(),
                data: json!({"payload":"{{var:join_payload}}"}),
            },
            Step::Text {
                text: "final ipc answer credential:{{env:ACPC_SUBAGENT_TOKEN}}".into(),
            },
            Step::Finish { stop_reason: None },
        ],
    }
}

fn hex_secret_text(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.windows(64).any(|window| {
        window.iter().all(|byte| byte.is_ascii_hexdigit())
            && window.iter().any(|byte| byte.is_ascii_digit())
            && window.iter().any(|byte| matches!(byte, b'a'..=b'f'))
    })
}

fn parse_operation_stdout(rows: &[Value], kind: &str) -> Value {
    let row = rows
        .iter()
        .find(|row| row["kind"].as_str() == Some(kind))
        .unwrap_or_else(|| panic!("{kind} record missing"));
    serde_json::from_str(row["stdout"].as_str().unwrap_or_default().trim())
        .unwrap_or_else(|_| panic!("{kind} stdout was not json: {row}"))
}

fn assert_delegation_environment(lead_rows: &[Value], worker_rows: &[Value]) {
    let lead_envs: Vec<&Value> = lead_rows
        .iter()
        .filter(|row| row["kind"].as_str() == Some("environment"))
        .collect();
    assert_eq!(
        lead_envs.len(),
        2,
        "lead restart count mismatch: {lead_rows:?}"
    );
    assert!(
        lead_envs.iter().any(
            |row| row["delegation_token_present"].as_bool() == Some(false)
                && row["delegation_socket_present"].as_bool() == Some(false)
                && row["delegation_shim_path_present"].as_bool() == Some(false)
        ),
        "clean lead probe missing: {lead_envs:?}"
    );
    assert!(
        lead_envs.iter().any(
            |row| row["delegation_token_present"].as_bool() == Some(true)
                && row["delegation_socket_present"].as_bool() == Some(true)
                && row["delegation_shim_path_present"].as_bool() == Some(true)
        ),
        "injected lead restart missing: {lead_envs:?}"
    );
    let worker_envs: Vec<&Value> = worker_rows
        .iter()
        .filter(|row| row["kind"].as_str() == Some("environment"))
        .collect();
    assert_eq!(worker_envs.len(), 2, "worker process count mismatch");
    assert!(
        worker_envs.iter().all(
            |row| row["delegation_token_present"].as_bool() == Some(false)
                && row["delegation_socket_present"].as_bool() == Some(false)
                && row["delegation_shim_path_present"].as_bool() == Some(false)
        ),
        "leaf worker received delegation state: {worker_envs:?}"
    );
}

fn assert_ipc_session(lead_rows: &[Value]) {
    let news: Vec<&Value> = lead_rows
        .iter()
        .filter(|row| row["kind"].as_str() == Some("session_new"))
        .collect();
    assert_eq!(news.len(), 1, "clean probe created a session: {news:?}");
    assert_eq!(news[0]["mcp_servers"].as_array().map(Vec::len), Some(0));
    let system = news[0]["system_text"].as_str().unwrap_or_default();
    for segment in prompt_file("delegation/channel_ipc.md").split("{{command}}") {
        let segment = segment.trim();
        if !segment.is_empty() {
            assert!(
                system.contains(segment),
                "IPC system prompt missing segment {segment:?}"
            );
        }
    }
}

fn assert_ipc_cancellations(lead_rows: &[Value]) {
    let initial_cancel = parse_operation_stdout(lead_rows, "ipc_cancel");
    assert_eq!(initial_cancel["status"].as_str(), Some("cancelled"));
    assert_eq!(initial_cancel["already_finished"].as_bool(), Some(false));
    let repeated_cancel = parse_operation_stdout(lead_rows, "ipc_cancel_again");
    assert_eq!(repeated_cancel["status"].as_str(), Some("already_finished"));
    assert_eq!(repeated_cancel["already_finished"].as_bool(), Some(true));
    assert_eq!(
        repeated_cancel["terminal_state"].as_str(),
        Some("cancelled")
    );
}

fn assert_ipc_outcomes(lead_rows: &[Value]) {
    let join = lead_rows
        .iter()
        .find(|row| row["kind"].as_str() == Some("join"))
        .expect("join record");
    let outcomes = join["payload"]["outcomes"]
        .as_array()
        .expect("join outcomes");
    assert!(
        outcomes
            .iter()
            .any(|outcome| outcome["label"].as_str() == Some("alpha")
                && outcome["status"].as_str() == Some("done")
                && outcome["report"].as_str() == Some("alpha task answer")),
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
}

async fn ipc_channel_case(null_capabilities: bool) {
    let world = AcpcWorld::new();
    let gate = world.workspace.join("worker-gate");
    let (mut lead, lead_log, lead_records) =
        orchestration_capability_scenario(&world, "lead", FakeVersion::V1, true, false, false);
    lead.expect_delegation_env = None;
    lead.capabilities.mcp_capabilities_null = null_capabilities;
    lead.prompts = vec![
        PromptScript {
            expect_text: Some("root task".into()),
            ack: None,
            steps: ipc_lead_steps(&gate),
        },
        ipc_join_prompt(),
    ];
    let (mut worker, worker_log, worker_records) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompts = vec![simple_join_worker(&gate)];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let completed = world
        .prompt_extra(
            "lead",
            "root task",
            &["--worker", "worker", "--allow-automated-workers"],
        )
        .await;
    assert!(
        completed.success(),
        "IPC orchestration failed: stderr={}\nlead-log={}\nworker-log={}",
        completed.stderr,
        std::fs::read_to_string(&lead_log).unwrap_or_default(),
        std::fs::read_to_string(&worker_log).unwrap_or_default()
    );
    assert_eq!(
        completed.stdout,
        "Delegation started.\nfinal ipc answer credential:[redacted delegation secret]"
    );
    assert_logs_clean(&[lead_log, worker_log]);
    let lead_rows = read_jsonl(&lead_records);
    let worker_rows = read_jsonl(&worker_records);
    assert_delegation_environment(&lead_rows, &worker_rows);
    assert_ipc_session(&lead_rows);
    assert_ipc_cancellations(&lead_rows);
    assert_ipc_outcomes(&lead_rows);
    let session_id = completed.session_id().expect("session id");
    let events = world.replay_events(&session_id, None).await;
    assert!(
        !events
            .iter()
            .any(|event| event["kind"].as_str() == Some("permission_requested")),
        "delegation helper approval reached canonical history: {events:?}"
    );
    let serialized = format!(
        "{}{}{}",
        completed.stdout,
        completed.stderr,
        serde_json::to_string(&events).unwrap_or_default()
    );
    assert!(
        !hex_secret_text(&serialized),
        "raw delegation credential reached output"
    );
}

#[tokio::test]
async fn ipc_environment_cli_join_and_redaction() {
    ipc_channel_case(false).await;
}
